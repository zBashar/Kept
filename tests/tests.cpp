// Tests that work on real files, in a folder of their own below %TEMP%. Run build/tests.exe on Windows.
#include "app.h"
#include <cstdio>

static int passed, failed;
static void Check(bool ok, const char* what, int line)
{
    if (ok) { passed++; return; }
    failed++;
    printf("FAILED line %d: %s\n", line, what);
    fflush(stdout);
}
#define CHECK(x) Check(x, #x, __LINE__)

static wstring root;
static wstring At(const wstring& name) { return Join(root, name); }
static bool Exists(const wstring& path) { return GetFileAttributesW(LongPath(path).c_str()) != INVALID_FILE_ATTRIBUTES; }
static void MakeFolder(const wstring& path) { CreateDirectoryW(LongPath(path).c_str(), nullptr); }

static void Write(const wstring& path, const std::string& text)
{
    HANDLE h = CreateFileW(LongPath(path).c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr);
    DWORD n = 0;
    WriteFile(h, text.data(), (DWORD)text.size(), &n, nullptr);
    CloseHandle(h);
}

static std::string Read(const wstring& path)
{
    HANDLE h = CreateFileW(LongPath(path).c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
    if (h == INVALID_HANDLE_VALUE) return "<missing>";
    char b[256];
    DWORD n = 0;
    ReadFile(h, b, sizeof b, &n, nullptr);
    CloseHandle(h);
    return std::string(b, n);
}

static JobResult Run(JobKind kind, std::vector<wstring> paths, const wstring& folder = L"", std::vector<wstring> names = {}, UndoList undo = {})
{
    Job job;
    job.kind = kind;
    job.paths = paths;
    job.folder = folder;
    job.names = names;
    job.undo = undo;
    job.quiet = true;
    JobResult result;
    RunJob(job, result);
    return result;
}
static JobResult Back(const JobResult& r) { return Run(JobKind::Undo, {}, L"", {}, r.undo); }

static void Names()
{
    CHECK(Join(L"C:\\", L"a") == L"C:\\a");
    CHECK(Join(L"C:\\a", L"b") == L"C:\\a\\b");
    CHECK(Parent(L"C:\\a\\b") == L"C:\\a");
    CHECK(Parent(L"C:\\a") == L"C:\\");
    CHECK(Parent(L"C:\\") == L"");
    CHECK(Parent(L"\\\\server\\share\\a") == L"\\\\server\\share");
    CHECK(Parent(L"\\\\server\\share") == L"");
    CHECK(LeafName(L"C:\\a\\b.txt") == L"b.txt");
    CHECK(LeafName(L"C:\\") == L"C:\\");
    CHECK(Extension(L"Poster.PNG") == L".png");
    CHECK(Extension(L".gitignore") == L"");
    CHECK(Extension(L"v1. final") == L"");
    CHECK(Stem(L"a.b.psd") == L"a.b");
    CHECK(Inside(L"C:\\Work\\a", L"c:\\work"));
    CHECK(Inside(L"C:\\Work", L"C:\\Work\\"));
    CHECK(!Inside(L"C:\\Workshop", L"C:\\Work"));
    CHECK(Inside(L"C:\\Work", L"C:\\"));
    CHECK(!GoodName(L"a/b"));
    CHECK(!GoodName(L"a."));
    CHECK(!GoodName(L""));
    CHECK(GoodName(L"\x0634\x0639\x0627\x0631.ai"));
    CHECK(Matches(Fold(L"Final Logo v2.ai"), Words(L"LOGO final")));
    CHECK(!Matches(Fold(L"Final Logo v2.ai"), Words(L"logo v3")));
    CHECK(Matches(Fold(L"Poster.png"), Words(L"*.png")));
    CHECK(Matches(Fold(L"\x0623\x062D\x0645\x062F"), Words(L"\x0627\x062D\x0645\x062F"))); // with and without hamza
    CHECK(Words(L"   ").empty());
    CHECK(Newer(L"1.0.1", L"1.0.0") && Newer(L"0.10.0", L"0.9.0") && !Newer(L"1.0.0", L"1.0.0"));
    CHECK(Newer(L"0.1.0-test.10", L"0.1.0-test.9") && Newer(L"0.1.0", L"0.1.0-test.9") && !Newer(L"0.1.0-test.9", L"0.1.0") && !Newer(L"", L"0.1.0"));
    CHECK(Sha256("abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

static void Listing_()
{
    const wstring f = At(L"list");
    MakeFolder(f);
    MakeFolder(Join(f, L"Zoo"));
    Write(Join(f, L"Invoice 10.txt"), "1234567890");
    Write(Join(f, L"Invoice 2.txt"), "12");
    Write(Join(f, L"\x0635\x0648\x0631.txt"), "x");
    Write(Join(f, L"secret.txt"), "x");
    SetFileAttributesW(Join(f, L"secret.txt").c_str(), FILE_ATTRIBUTE_HIDDEN);
    std::vector<Item> items;
    CHECK(ReadFolder(f, false, items) == 0);
    CHECK(items.size() == 4);
    SortItems(items, Sort::Name, false);
    CHECK(items[0].name == L"Zoo" && items[1].name == L"Invoice 2.txt" && items[2].name == L"Invoice 10.txt");
    SortItems(items, Sort::Size, true);
    CHECK(items[0].name == L"Zoo" && items[1].name == L"Invoice 10.txt");
    items.clear();
    ReadFolder(f, true, items);
    CHECK(items.size() == 5);
    items.clear();
    CHECK(ReadFolder(At(L"nothing here"), false, items) == ERROR_PATH_NOT_FOUND);

    wstring deep = f;
    for (int i = 0; i < 8; i++) { deep = Join(deep, wstring(50, L'd')); MakeFolder(deep); }
    Write(Join(deep, L"end.txt"), "far down");
    items.clear();
    CHECK(deep.size() > 400 && ReadFolder(deep, false, items) == 0 && items.size() == 1);

    CHECK(SamePath(ResolveTyped(L" \"" + f + L"\\\" ", L""), f));
    CHECK(SamePath(ResolveTyped(L"zoo", f), Join(f, L"Zoo")));
    CHECK(SamePath(ResolveTyped(L"..", f), root));
    CHECK(ResolveTyped(L"no such thing", f).empty());
    CHECK(!ResolveTyped(L"%WINDIR%", f).empty());
    CHECK(ResolveTyped(L"c:", f) == L"C:\\");
    CHECK(ResolveTyped(f + L"\\zOO", L"") == Join(f, L"Zoo"));
}

static void Jobs()
{
    const wstring a = At(L"a"), b = At(L"b"), file = Join(a, L"one.txt");
    MakeFolder(a);
    MakeFolder(b);
    Write(file, "one");

    JobResult r = Run(JobKind::Copy, { file }, b);
    CHECK(r.result == S_OK && Read(Join(b, L"one.txt")) == "one" && Read(file) == "one");
    CHECK(r.made.size() == 1 && r.undo.size() == 1);
    Back(r);
    CHECK(!Exists(Join(b, L"one.txt")) && Read(file) == "one");

    r = Run(JobKind::Copy, { file }, a); // next to itself
    CHECK(r.made.size() == 1 && r.made[0] != file && Read(r.made[0]) == "one");
    Back(r);
    CHECK(Read(file) == "one" && !Exists(r.made[0]));

    r = Run(JobKind::Move, { file }, b);
    CHECK(!Exists(file) && Read(Join(b, L"one.txt")) == "one");
    Back(r);
    CHECK(Read(file) == "one" && !Exists(Join(b, L"one.txt")));

    r = Run(JobKind::Rename, { file }, L"", { L"two.txt" });
    CHECK(!Exists(file) && Read(Join(a, L"two.txt")) == "one");
    Back(r);
    CHECK(Read(file) == "one" && !Exists(Join(a, L"two.txt")));
    r = Run(JobKind::Rename, { file }, L"", { L"ONE.txt" }); // only the capitals
    std::vector<Item> items;
    ReadFolder(a, false, items);
    CHECK(items.size() == 1 && items[0].name == L"ONE.txt" && r.undo.size() == 1);
    Back(r);

    r = Run(JobKind::Recycle, { file });
    CHECK(!Exists(file) && r.undo.size() == 1);
    Back(r);
    CHECK(Read(file) == "one");

    const wstring full = Join(a, L"folder");
    MakeFolder(full);
    Write(Join(full, L"inside.txt"), "inside");
    r = Run(JobKind::Recycle, { full, file });
    CHECK(!Exists(full) && !Exists(file) && r.undo.size() == 2);
    Back(r);
    CHECK(Read(Join(full, L"inside.txt")) == "inside" && Read(file) == "one");

    r = Run(JobKind::NewFolder, {}, b, { L"New folder" });
    const JobResult r2 = Run(JobKind::NewFolder, {}, b, { L"New folder" });
    CHECK(Exists(Join(b, L"New folder")) && r2.made.size() == 1 && r2.made[0] != Join(b, L"New folder"));
    Back(r2);
    Back(r);
    CHECK(!Exists(Join(b, L"New folder")) && r2.made.size() == 1 && !Exists(r2.made[0]));

    // Copying into a folder that is there already: undoing must not take the older files away.
    const wstring there = Join(b, L"folder");
    MakeFolder(there);
    Write(Join(there, L"older.txt"), "older");
    r = Run(JobKind::Copy, { full }, b);
    CHECK(Read(Join(there, L"inside.txt")) == "inside" && Read(Join(there, L"older.txt")) == "older");
    CHECK(r.undo.empty());
    r = Run(JobKind::Move, { full }, b);
    CHECK(r.undo.empty() && Read(Join(there, L"older.txt")) == "older");

    // A folder with files inside counts as one thing to undo.
    MakeFolder(full);
    Write(Join(full, L"x.txt"), "x");
    MakeFolder(At(L"c"));
    r = Run(JobKind::Copy, { full }, At(L"c"));
    CHECK(r.undo.size() == 1);
    Back(r);
    CHECK(!Exists(At(L"c\\folder")) && Read(Join(full, L"x.txt")) == "x");

    r = Run(JobKind::Destroy, { file });
    CHECK(!Exists(file) && r.undo.empty());
    r = Run(JobKind::Copy, { file }, b); // gone
    CHECK(FAILED(r.result) && r.stopped);
}

static std::vector<Listing*> heard;
static int changes;
static LRESULT CALLBACK Ear(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_LISTED) { heard.push_back((Listing*)l); return 0; }
    if (m == WM_CHANGED) { changes++; return 0; }
    return DefWindowProcW(h, m, w, l);
}
static void Pump(const std::function<bool()>& until)
{
    const ULONGLONG end = GetTickCount64() + 5000;
    while (!until() && GetTickCount64() < end)
    {
        MSG m;
        while (PeekMessageW(&m, nullptr, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
}

static void Background()
{
    WNDCLASSW c = {};
    c.lpfnWndProc = Ear;
    c.lpszClassName = L"KeptTestEar";
    RegisterClassW(&c);
    HWND ear = CreateWindowW(c.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, nullptr, nullptr);

    const wstring f = At(L"search");
    MakeFolder(f);
    MakeFolder(Join(f, L"Clients"));
    MakeFolder(Join(f, L"Clients\\Logo"));
    Write(Join(f, L"Clients\\Logo\\poster final.txt"), "x");
    Write(Join(f, L"poster.txt"), "x");
    auto cancel = std::make_shared<std::atomic<bool>>(false);
    SearchInBackground(ear, 1, 7, f, L"poster", false, cancel);
    Pump([] { return !heard.empty() && heard.back()->done; });
    std::vector<Item> all;
    for (Listing* l : heard) { CHECK(l->serial == 7 && l->search); all.insert(all.end(), l->items.begin(), l->items.end()); }
    CHECK(all.size() == 2 && all[0].name == L"poster.txt" && all[1].where == L"Clients\\Logo");

    Watcher watcher;
    watcher.Start(ear, 3, f);
    Sleep(200);
    Write(Join(f, L"new.txt"), "x");
    Pump([] { return changes > 0; });
    CHECK(changes > 0);
    watcher.Stop();
    CHECK(RemoveDirectoryW(Join(f, L"Clients\\Logo").c_str()) == FALSE); // not empty
    CHECK(Run(JobKind::Destroy, { f }).result == S_OK && !Exists(f));     // nothing holds on to it

    const wstring g = At(L"clip");
    MakeFolder(g);
    Write(Join(g, L"\x0627.txt"), "x");
    CHECK(PutOnClipboard({ Join(g, L"\x0627.txt") }, true));
    ComPtr<IDataObject> data;
    OleGetClipboard(&data);
    const std::vector<wstring> paths = PathsFrom(data.Get());
    CHECK(paths.size() == 1 && paths[0] == Join(g, L"\x0627.txt"));
    CHECK(ClipboardIsOurs() && ClipboardHasFiles());
    CHECK(PutText(nullptr, L"text") && TextFromClipboard(nullptr) == L"text" && !ClipboardIsOurs());
    DestroyWindow(ear);
}

// tests.exe update <address> <program> <version>: updates that program from a server of the test, and prints what happened.
int wmain(int count, wchar_t** words)
{
    if (count == 5)
    {
        wstring version;
        const Update what = UpdateFrom({ words[2] }, words[3], words[4], version);
        printf("%d %ls\n", (int)what, version.c_str());
        return 0;
    }
    OleInitialize(nullptr);
    wchar_t temp[MAX_PATH], whole[MAX_PATH];
    GetTempPathW(MAX_PATH, temp);
    GetLongPathNameW(temp, whole, MAX_PATH);
    root = Join(whole, L"kept-tests-" + std::to_wstring(GetCurrentProcessId()));
    MakeFolder(root);
    printf("names\n"); fflush(stdout);
    Names();
    printf("listing\n"); fflush(stdout);
    Listing_();
    printf("jobs\n"); fflush(stdout);
    Jobs();
    printf("background\n"); fflush(stdout);
    Background();
    Run(JobKind::Destroy, { root });
    printf("%d passed, %d failed\n", passed, failed);
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), failed ? 1 : 0);
    return 0;
}
