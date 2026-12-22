// The parts of Windows that other programs plug into: the clipboard, the right-click menu, opening files.
#include "app.h"

ComPtr<IShellItemArray> ShellItems(const std::vector<wstring>& paths)
{
    std::vector<PIDLIST_ABSOLUTE> ids;
    for (const wstring& p : paths)
    {
        PIDLIST_ABSOLUTE id = nullptr;
        if (SUCCEEDED(SHParseDisplayName(p.c_str(), nullptr, &id, 0, nullptr))) ids.push_back(id);
    }
    ComPtr<IShellItemArray> items;
    if (!ids.empty()) SHCreateShellItemArrayFromIDLists((UINT)ids.size(), (PCIDLIST_ABSOLUTE_ARRAY)ids.data(), &items);
    for (PIDLIST_ABSOLUTE id : ids) CoTaskMemFree(id);
    return items;
}

ComPtr<IDataObject> DataFor(const std::vector<wstring>& paths)
{
    ComPtr<IDataObject> data;
    if (ComPtr<IShellItemArray> items = ShellItems(paths)) items->BindToHandler(nullptr, BHID_DataObject, IID_PPV_ARGS(&data));
    return data;
}

std::vector<wstring> PathsFrom(IDataObject* data)
{
    std::vector<wstring> paths;
    FORMATETC format = { CF_HDROP, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL };
    STGMEDIUM medium = {};
    if (!data || FAILED(data->GetData(&format, &medium))) return paths;
    HDROP drop = (HDROP)medium.hGlobal;
    for (UINT i = 0, n = DragQueryFileW(drop, 0xFFFFFFFF, nullptr, 0); i < n; i++)
    {
        wstring path(DragQueryFileW(drop, i, nullptr, 0) + 1, 0);
        path.resize(DragQueryFileW(drop, i, path.data(), (UINT)path.size()));
        if (!path.empty()) paths.push_back(path);
    }
    ReleaseStgMedium(&medium);
    return paths;
}

static CLIPFORMAT EffectFormat() { static const CLIPFORMAT f = (CLIPFORMAT)RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT); return f; }

static ComPtr<IDataObject> ours;
bool ClipboardIsOurs() { return ours && OleIsCurrentClipboard(ours.Get()) == S_OK; }

bool PutOnClipboard(const std::vector<wstring>& paths, bool cut)
{
    ComPtr<IDataObject> data = DataFor(paths);
    if (!data) return false;
    FORMATETC format = { EffectFormat(), nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL };
    STGMEDIUM medium = {};
    medium.tymed = TYMED_HGLOBAL;
    medium.hGlobal = GlobalAlloc(GMEM_MOVEABLE, sizeof(DWORD));
    if (!medium.hGlobal) return false;
    *(DWORD*)GlobalLock(medium.hGlobal) = cut ? DROPEFFECT_MOVE : DROPEFFECT_COPY | DROPEFFECT_LINK;
    GlobalUnlock(medium.hGlobal);
    if (FAILED(data->SetData(&format, &medium, TRUE)))
    {
        ReleaseStgMedium(&medium);
        if (cut) return false; // it would be pasted as a copy, which is not what was asked
    }
    if (FAILED(OleSetClipboard(data.Get()))) return false;
    ours = data;
    return true;
}

bool ClipboardHasFiles() { return IsClipboardFormatAvailable(CF_HDROP); }

bool PutText(HWND window, const wstring& text)
{
    if (!OpenClipboard(window)) return false;
    EmptyClipboard();
    const size_t bytes = (text.size() + 1) * sizeof(wchar_t);
    HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, bytes);
    if (memory)
    {
        memcpy(GlobalLock(memory), text.c_str(), bytes);
        GlobalUnlock(memory);
        if (!SetClipboardData(CF_UNICODETEXT, memory)) { GlobalFree(memory); memory = nullptr; }
    }
    CloseClipboard();
    return memory != nullptr;
}

wstring TextFromClipboard(HWND window)
{
    wstring text;
    if (!OpenClipboard(window)) return text;
    if (HANDLE memory = GetClipboardData(CF_UNICODETEXT))
        if (const wchar_t* p = (const wchar_t*)GlobalLock(memory)) { text = p; GlobalUnlock(memory); }
    CloseClipboard();
    return text;
}

void OpenFile(HWND window, const wstring& path)
{
    SHELLEXECUTEINFOW info = { sizeof info };
    const wstring folder = Parent(path);
    info.fMask = SEE_MASK_ASYNCOK | SEE_MASK_FLAG_LOG_USAGE;
    info.hwnd = window;
    info.lpFile = path.c_str();
    info.lpDirectory = folder.empty() ? nullptr : folder.c_str();
    info.nShow = SW_SHOWNORMAL;
    ShellExecuteExW(&info);
}

void ShowProperties(HWND window, const std::vector<wstring>& paths)
{
    if (paths.size() == 1) SHObjectProperties(window, SHOP_FILEPATH, paths[0].c_str(), nullptr);
    else if (ComPtr<IDataObject> data = DataFor(paths)) SHMultiFileProperties(data.Get(), 0);
}

wstring ResolveTyped(const wstring& typed, const wstring& current)
{
    wstring text = typed;
    while (!text.empty() && (text.back() == L' ' || text.back() == L'"')) text.pop_back();
    while (!text.empty() && (text[0] == L' ' || text[0] == L'"')) text.erase(0, 1);
    if (text.empty()) return L"";
    wchar_t wide[2048];
    if (const DWORD n = ExpandEnvironmentStringsW(text.c_str(), wide, ARRAYSIZE(wide)); n && n <= ARRAYSIZE(wide)) text = wide;
    std::replace(text.begin(), text.end(), L'/', L'\\');
    if (text.size() == 2 && text[1] == L':') text += L'\\';
    // "c:\windows" becomes "C:\Windows", the way it is really written
    auto written = [](wstring path)
    {
        if (path.size() > 1 && path[1] == L':') path[0] = towupper(path[0]);
        for (size_t at = path.size() > 2 && path[1] == L':' ? 3 : wstring::npos; at < path.size();)
        {
            const size_t end = std::min(path.find(L'\\', at), path.size());
            WIN32_FIND_DATAW found;
            HANDLE h = FindFirstFileW(LongPath(path.substr(0, end)).c_str(), &found);
            if (h == INVALID_HANDLE_VALUE) break;
            FindClose(h);
            path.replace(at, end - at, found.cFileName);
            at += wcslen(found.cFileName) + 1;
        }
        return path;
    };
    const bool whole = text.size() > 2 && (text[1] == L':' || text.rfind(L"\\\\", 0) == 0);
    auto there = [](const wstring& p) { return GetFileAttributesW(LongPath(p).c_str()) != INVALID_FILE_ATTRIBUTES; };
    if (!whole && !current.empty())
    {
        wchar_t full[2048];
        const wstring below = text[0] == L'\\' ? current.substr(0, 2) + text : Join(current, text);
        const DWORD n = GetFullPathNameW(below.c_str(), ARRAYSIZE(full), full, nullptr);
        if (n && n < ARRAYSIZE(full) && there(full)) return written(full);
    }
    if (whole)
    {
        wchar_t full[2048];
        const DWORD n = GetFullPathNameW(text.c_str(), ARRAYSIZE(full), full, nullptr);
        if (n && n < ARRAYSIZE(full)) text = full;
        while (text.size() > 3 && text.back() == L'\\') text.pop_back();
        return there(text) ? written(text) : L"";
    }
    // Names such as "shell:startup" or "Downloads"
    PIDLIST_ABSOLUTE id = nullptr;
    wstring path;
    if (SUCCEEDED(SHParseDisplayName(text.c_str(), nullptr, &id, 0, nullptr)))
    {
        wchar_t found[MAX_PATH];
        if (SHGetPathFromIDListW(id, found)) path = found;
        CoTaskMemFree(id);
    }
    return path;
}

wstring LinkTarget(const wstring& path)
{
    if (Extension(path) != L".lnk") return L"";
    ComPtr<IShellLinkW> link;
    ComPtr<IPersistFile> file;
    wchar_t target[MAX_PATH] = {};
    if (FAILED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link))) || FAILED(link.As(&file)) || FAILED(file->Load(path.c_str(), STGM_READ))) return L"";
    if (link->GetPath(target, MAX_PATH, nullptr, 0) != S_OK || !IsFolder(target)) return L"";
    return target;
}

static ComPtr<IShellFolder> FolderObject(const wstring& path)
{
    ComPtr<IShellItem> item;
    ComPtr<IShellFolder> folder;
    if (SUCCEEDED(SHCreateItemFromParsingName(path.c_str(), nullptr, IID_PPV_ARGS(&item)))) item->BindToHandler(nullptr, BHID_SFObject, IID_PPV_ARGS(&folder));
    return folder;
}

bool DropWithWindows(HWND window, IDataObject* data, const wstring& folder)
{
    ComPtr<IDropTarget> drop;
    ComPtr<IShellFolder> f = FolderObject(folder);
    if (!f || FAILED(f->CreateViewObject(window, IID_PPV_ARGS(&drop)))) return false;
    POINTL at = {};
    DWORD effect = DROPEFFECT_COPY;
    if (FAILED(drop->DragEnter(data, MK_LBUTTON, at, &effect)) || !effect) { drop->DragLeave(); return false; }
    effect = DROPEFFECT_COPY;
    return SUCCEEDED(drop->Drop(data, MK_LBUTTON, at, &effect)) && effect;
}

// ---------------------------------------------------------------- the right-click menu

static ComPtr<IContextMenu2> open2; // only while a menu is showing: its submenus are drawn and filled through messages
static ComPtr<IContextMenu3> open3;

bool ShellMenuMessage(UINT message, WPARAM w, LPARAM l, LRESULT& result)
{
    if (message != WM_INITMENUPOPUP && message != WM_DRAWITEM && message != WM_MEASUREITEM && message != WM_MENUCHAR) return false;
    if (open3) return SUCCEEDED(open3->HandleMenuMsg2(message, w, l, &result));
    if (open2 && message != WM_MENUCHAR) { result = message == WM_INITMENUPOPUP ? 0 : TRUE; return SUCCEEDED(open2->HandleMenuMsg(message, w, l)); }
    return false;
}

MenuChoice ShowShellMenu(HWND window, POINT at, const wstring& folder, const std::vector<wstring>& paths, bool more, const std::vector<MenuExtra>& extras)
{
    MenuChoice choice;
    ComPtr<IContextMenu> menu;
    if (paths.empty()) { if (ComPtr<IShellFolder> f = FolderObject(folder)) f->CreateViewObject(window, IID_PPV_ARGS(&menu)); }
    else if (ComPtr<IShellItemArray> items = ShellItems(paths)) items->BindToHandler(nullptr, BHID_SFUIObject, IID_PPV_ARGS(&menu));

    const UINT first = 1000, last = 0x7FFF;
    HMENU popup = CreatePopupMenu();
    UINT place = 0;
    for (const MenuExtra& e : extras) InsertMenuW(popup, place++, MF_BYPOSITION | (e.id ? MF_STRING : MF_SEPARATOR), e.id, e.text);
    if (menu)
    {
        if (place) InsertMenuW(popup, place++, MF_BYPOSITION | MF_SEPARATOR, 0, nullptr);
        UINT flags = CMF_NORMAL | (more ? CMF_EXTENDEDVERBS : 0);
        if (!paths.empty()) flags |= CMF_CANRENAME | CMF_ITEMMENU;
        menu->QueryContextMenu(popup, place, first, last, flags);
        menu.As(&open2);
        menu.As(&open3);
    }
    SetForegroundWindow(window);
    const UINT id = TrackPopupMenuEx(popup, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, window, nullptr);
    if (id && id < first) { choice.kind = MenuChoice::Ours; choice.id = (int)id; }
    else if (id && menu)
    {
        wchar_t verb[128] = {};
        if (FAILED(menu->GetCommandString(id - first, GCS_VERBW, nullptr, (LPSTR)verb, ARRAYSIZE(verb)))) verb[0] = 0;
        CharLowerW(verb);
        static const std::set<wstring> own = { L"rename", L"delete", L"cut", L"copy", L"paste", L"open", L"properties", L"undo", L"redo" };
        if (own.count(verb)) { choice.kind = MenuChoice::Verb; choice.verb = verb; } // these are done here, so they can be undone here
        else
        {
            CMINVOKECOMMANDINFOEX call = { sizeof call };
            call.fMask = CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE | CMIC_MASK_ASYNCOK | (GetKeyState(VK_CONTROL) < 0 ? CMIC_MASK_CONTROL_DOWN : 0) | (GetKeyState(VK_SHIFT) < 0 ? CMIC_MASK_SHIFT_DOWN : 0);
            call.hwnd = window;
            call.lpVerb = MAKEINTRESOURCEA(id - first);
            call.lpVerbW = MAKEINTRESOURCEW(id - first);
            call.lpDirectoryW = folder.c_str();
            call.nShow = SW_SHOWNORMAL;
            call.ptInvoke = at;
            menu->InvokeCommand((LPCMINVOKECOMMANDINFO)&call);
            choice.kind = MenuChoice::Done;
        }
    }
    open2.Reset();
    open3.Reset();
    DestroyMenu(popup);
    return choice;
}
