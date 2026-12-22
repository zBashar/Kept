// Everything that changes files. Windows itself does the work (IFileOperation), so its progress window, its questions about
// files with the same name and its permission prompt are the familiar ones, and deleted files land in the Recycle Bin.
// While it works, this notes what happened to each file, so that Ctrl+Z can take it back.
#include "app.h"
#include <thread>

static std::atomic<int> running = 0;
int JobsRunning() { return running; }

static wstring PathOf(IShellItem* item)
{
    LPWSTR text = nullptr;
    if (!item || FAILED(item->GetDisplayName(SIGDN_FILESYSPATH, &text))) return L"";
    wstring path = text;
    CoTaskMemFree(text);
    return path;
}

static bool Exists(const wstring& path) { return GetFileAttributesW(LongPath(path).c_str()) != INVALID_FILE_ATTRIBUTES; }

// Windows tells this about every file, also those inside the folders. Only the ones that were asked for are kept.
struct Notes : IFileOperationProgressSink
{
    LONG count = 1;
    const Job& job;
    JobResult& result;
    std::set<wstring> asked, there; // upper case paths: what was asked for, and what already stood at the destination

    Notes(const Job& j, JobResult& r) : job(j), result(r) {}
    virtual ~Notes() = default;
    static wstring Key(wstring path) { CharUpperBuffW(path.data(), (DWORD)path.size()); return path; }
    bool Asked(const wstring& path) const { return asked.count(Key(path)); }

    void Arrived(HRESULT hr, IShellItem* from, IShellItem* made, bool moved)
    {
        const wstring source = PathOf(from), path = PathOf(made);
        if (!Asked(source)) return;
        if (FAILED(hr) || path.empty()) { result.stopped = true; return; }
        result.made.push_back(path);
        // It went into or over something that was there before. Taking that back could take the older files along, so it is left alone.
        if (there.count(Key(path))) return;
        if (moved) result.undo.push_back({ UndoStep::MoveBack, path, Parent(source), LeafName(source), nullptr });
        else result.undo.push_back({ UndoStep::Remove, path, L"", L"", nullptr });
    }

    HRESULT STDMETHODCALLTYPE PostCopyItem(DWORD, IShellItem* from, IShellItem*, LPCWSTR, HRESULT hr, IShellItem* made) override { Arrived(hr, from, made, false); return S_OK; }
    HRESULT STDMETHODCALLTYPE PostMoveItem(DWORD, IShellItem* from, IShellItem*, LPCWSTR, HRESULT hr, IShellItem* made) override
    {
        if (job.kind != JobKind::Undo) Arrived(hr, from, made, true);
        else if (SUCCEEDED(hr) && made) result.made.push_back(PathOf(made));
        else result.stopped = true;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE PostRenameItem(DWORD, IShellItem* from, LPCWSTR, HRESULT hr, IShellItem* made) override
    {
        const wstring source = PathOf(from), path = PathOf(made);
        if (FAILED(hr) || path.empty()) { result.stopped = true; return S_OK; }
        result.made.push_back(path);
        if (job.kind == JobKind::Rename && !there.count(Key(path))) result.undo.push_back({ UndoStep::Rename, path, Parent(path), LeafName(source), nullptr });
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE PostNewItem(DWORD, IShellItem*, LPCWSTR, LPCWSTR, DWORD, HRESULT hr, IShellItem* made) override
    {
        const wstring path = PathOf(made);
        if (FAILED(hr) || path.empty()) { result.stopped = true; return S_OK; }
        result.made.push_back(path);
        result.undo.push_back({ UndoStep::Remove, path, L"", L"", nullptr });
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE PostDeleteItem(DWORD, IShellItem* from, HRESULT hr, IShellItem* made) override
    {
        const wstring source = PathOf(from);
        if (!Asked(source)) return S_OK;
        if (FAILED(hr)) { result.stopped = true; return S_OK; }
        PIDLIST_ABSOLUTE place = nullptr;
        if (job.kind == JobKind::Recycle && made && SUCCEEDED(SHGetIDListFromObject(made, &place)))
            result.undo.push_back({ UndoStep::Restore, source, Parent(source), LeafName(source), std::shared_ptr<ITEMIDLIST>(place, [](ITEMIDLIST* p) { CoTaskMemFree(p); }) });
        return S_OK;
    }

    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** out) override
    {
        if (id != IID_IUnknown && id != IID_IFileOperationProgressSink) { *out = nullptr; return E_NOINTERFACE; }
        *out = this;
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return InterlockedIncrement(&count); }
    ULONG STDMETHODCALLTYPE Release() override { const LONG n = InterlockedDecrement(&count); if (!n) delete this; return n; }
    HRESULT STDMETHODCALLTYPE StartOperations() override { return S_OK; }
    HRESULT STDMETHODCALLTYPE FinishOperations(HRESULT) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE PreRenameItem(DWORD, IShellItem*, LPCWSTR) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE PreMoveItem(DWORD, IShellItem*, IShellItem*, LPCWSTR) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE PreCopyItem(DWORD, IShellItem*, IShellItem*, LPCWSTR) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE PreDeleteItem(DWORD, IShellItem*) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE PreNewItem(DWORD, IShellItem*, LPCWSTR) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE UpdateProgress(UINT, UINT) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE ResetTimer() override { return S_OK; }
    HRESULT STDMETHODCALLTYPE PauseTimer() override { return S_OK; }
    HRESULT STDMETHODCALLTYPE ResumeTimer() override { return S_OK; }
};

static ComPtr<IShellItem> ItemAt(const wstring& path)
{
    ComPtr<IShellItem> item;
    SHCreateItemFromParsingName(path.c_str(), nullptr, IID_PPV_ARGS(&item));
    return item;
}

HRESULT RunJob(const Job& job, JobResult& result)
{
    result.job = job;
    ComPtr<IFileOperation> op;
    HRESULT hr = CoCreateInstance(CLSID_FileOperation, nullptr, CLSCTX_ALL, IID_PPV_ARGS(&op));
    if (FAILED(hr)) return result.result = hr;

    ComPtr<Notes> notes;
    notes.Attach(new Notes(job, result));
    for (const wstring& p : job.paths) notes->asked.insert(Notes::Key(p));

    // Without NOCONFIRMATION Windows asks before it replaces anything.
    DWORD flags = FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOFX_SHOWELEVATIONPROMPT;
    if (job.kind == JobKind::Recycle) flags |= FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING; // still asks when something is too big for the bin
    if (job.kind == JobKind::Destroy) flags = FOFX_SHOWELEVATIONPROMPT;                                         // Windows asks "permanently delete?"
    if (job.kind == JobKind::NewFolder) flags |= FOF_RENAMEONCOLLISION;
    const bool duplicate = job.kind == JobKind::Copy && !job.paths.empty() && SamePath(Parent(job.paths[0]), job.folder);
    if (duplicate) flags |= FOF_RENAMEONCOLLISION; // pasting next to the original makes "name - Copy"
    if (job.kind == JobKind::Undo)
    {
        // Undoing a copy deletes it, always to the Recycle Bin and never for good.
        flags |= FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING;
    }
    if (job.quiet) flags |= FOF_NO_UI;
    op->SetOperationFlags(flags);
    if (job.window) op->SetOwnerWindow(job.window);

    ComPtr<IShellItem> into;
    if (job.kind == JobKind::Copy || job.kind == JobKind::Move || job.kind == JobKind::NewFolder)
    {
        into = ItemAt(job.folder);
        if (!into) return result.result = HRESULT_FROM_WIN32(ERROR_PATH_NOT_FOUND);
    }

    int planned = 0;
    for (size_t i = 0; i < job.paths.size(); i++)
    {
        const wstring& path = job.paths[i];
        ComPtr<IShellItem> item = ItemAt(path);
        if (!item) { result.stopped = true; continue; }
        hr = S_OK;
        if (job.kind == JobKind::Copy || job.kind == JobKind::Move)
        {
            const wstring there = Join(job.folder, LeafName(path));
            if (!duplicate && Exists(there)) notes->there.insert(Notes::Key(there));
            hr = job.kind == JobKind::Copy ? op->CopyItem(item.Get(), into.Get(), nullptr, notes.Get()) : op->MoveItem(item.Get(), into.Get(), nullptr, notes.Get());
        }
        else if (job.kind == JobKind::Recycle || job.kind == JobKind::Destroy) hr = op->DeleteItem(item.Get(), notes.Get());
        else if (job.kind == JobKind::Rename)
        {
            const wstring there = Join(Parent(path), job.names[i]);
            if (!SamePath(there, path) && Exists(there)) notes->there.insert(Notes::Key(there));
            hr = op->RenameItem(item.Get(), job.names[i].c_str(), notes.Get());
        }
        if (SUCCEEDED(hr)) planned++; else result.stopped = true;
    }
    if (job.kind == JobKind::NewFolder && SUCCEEDED(hr = op->NewItem(into.Get(), FILE_ATTRIBUTE_DIRECTORY, job.names[0].c_str(), nullptr, notes.Get()))) planned++;
    if (job.kind == JobKind::Undo) for (auto step = job.undo.rbegin(); step != job.undo.rend(); ++step)
    {
        ComPtr<IShellItem> item, home;
        if (step->kind == UndoStep::Restore) SHCreateItemFromIDList(step->bin.get(), IID_PPV_ARGS(&item));
        else item = ItemAt(step->path);
        if (step->kind == UndoStep::MoveBack || step->kind == UndoStep::Restore) home = ItemAt(step->folder);
        if (!item || (!home && (step->kind == UndoStep::MoveBack || step->kind == UndoStep::Restore))) { result.stopped = true; continue; }
        switch (step->kind)
        {
        case UndoStep::Rename: hr = op->RenameItem(item.Get(), step->name.c_str(), notes.Get()); break;
        case UndoStep::Remove: hr = op->DeleteItem(item.Get(), notes.Get()); break;
        default: hr = op->MoveItem(item.Get(), home.Get(), step->name.c_str(), notes.Get());
        }
        if (SUCCEEDED(hr)) planned++; else result.stopped = true;
    }
    if (!planned) return result.result = FAILED(hr) ? hr : HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND);

    result.result = op->PerformOperations();
    BOOL aborted = FALSE;
    if (SUCCEEDED(op->GetAnyOperationsAborted(&aborted)) && aborted) result.stopped = true;
    return result.result;
}

void StartJob(Job job)
{
    running++;
    std::thread([job = std::move(job)]
    {
        OleInitialize(nullptr);
        auto* result = new JobResult;
        RunJob(job, *result);
        running--;
        Send(job.window, WM_JOBDONE, 0, result);
        OleUninitialize();
    }).detach();
}
