// Reading folders, searching below them and watching them. Nothing here changes a file.
#include "app.h"
#include <dbt.h>
#include <mutex>
#include <thread>

wstring Join(const wstring& folder, const wstring& name)
{
    if (folder.empty()) return name;
    if (name.empty()) return folder;
    return folder.back() == L'\\' ? folder + name : folder + L'\\' + name;
}

wstring Parent(const wstring& path)
{
    wstring p = path;
    while (p.size() > 3 && p.back() == L'\\') p.pop_back();
    if (p.size() <= 3) return L"";
    const size_t cut = p.find_last_of(L'\\');
    if (cut == wstring::npos) return L"";
    if (p.rfind(L"\\\\", 0) == 0) // \\server\share has nothing above it that can be listed as files
    {
        const size_t share = p.find(L'\\', 2);
        if (share == wstring::npos || p.find(L'\\', share + 1) == wstring::npos) return L"";
    }
    return cut == 2 ? p.substr(0, 3) : p.substr(0, cut);
}

wstring LeafName(const wstring& path)
{
    if (path.size() <= 3) return path;
    wstring p = path;
    while (p.back() == L'\\') p.pop_back();
    const size_t cut = p.find_last_of(L'\\');
    return cut == wstring::npos ? p : p.substr(cut + 1);
}

wstring Extension(const wstring& name)
{
    const size_t dot = name.find_last_of(L'.');
    if (dot == wstring::npos || dot == 0) return L"";
    wstring e = name.substr(dot);
    if (e.size() < 2 || e.find(L' ') != wstring::npos) return L"";
    CharLowerBuffW(e.data(), (DWORD)e.size());
    return e;
}

wstring Stem(const wstring& name) { return name.substr(0, name.size() - Extension(name).size()); }

wstring LongPath(const wstring& path)
{
    if (path.size() < 240 || path.rfind(L"\\\\?\\", 0) == 0) return path;
    return path.rfind(L"\\\\", 0) == 0 ? L"\\\\?\\UNC" + path.substr(1) : L"\\\\?\\" + path;
}

static wstring Trimmed(const wstring& path)
{
    wstring p = path;
    while (p.size() > 3 && p.back() == L'\\') p.pop_back();
    return p;
}

static bool Equal(const wchar_t* a, const wchar_t* b, size_t length) { return CompareStringOrdinal(a, (int)length, b, (int)length, TRUE) == CSTR_EQUAL; }

bool SamePath(const wstring& a, const wstring& b)
{
    const wstring x = Trimmed(a), y = Trimmed(b);
    return x.size() == y.size() && Equal(x.c_str(), y.c_str(), x.size());
}

bool Inside(const wstring& path, const wstring& folder)
{
    if (SamePath(path, folder)) return true;
    wstring f = Trimmed(folder);
    if (f.empty()) return false;
    if (f.back() != L'\\') f += L'\\';
    return path.size() > f.size() && Equal(path.c_str(), f.c_str(), f.size());
}

bool IsFolder(const wstring& path)
{
    const DWORD a = GetFileAttributesW(LongPath(path).c_str());
    return a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY);
}

bool SameVolume(const wstring& a, const wstring& b)
{
    wchar_t x[MAX_PATH] = {}, y[MAX_PATH] = {};
    return GetVolumePathNameW(a.c_str(), x, MAX_PATH) && GetVolumePathNameW(b.c_str(), y, MAX_PATH) && !lstrcmpiW(x, y);
}

bool GoodName(const wstring& name)
{
    if (name.empty() || name == L"." || name == L"..") return false;
    if (name.back() == L' ' || name.back() == L'.') return false; // Windows drops these without saying so
    for (wchar_t c : name) if (c < 32 || wcschr(L"\\/:*?\"<>|", c)) return false;
    return true;
}

wstring Fold(const wstring& text)
{
    wstring out;
    out.reserve(text.size());
    for (wchar_t c : text)
    {
        if ((c >= 0x064B && c <= 0x065F) || c == 0x0670 || c == 0x0640) continue; // vowel marks and the stretching line
        if (c == 0x0622 || c == 0x0623 || c == 0x0625 || c == 0x0671) c = 0x0627; // every alef is an alef
        if (c == 0x0649) c = 0x064A;                                              // final yeh with or without dots
        if (c == 0x0629) c = 0x0647;                                              // teh marbuta and heh
        out += c;
    }
    CharLowerBuffW(out.data(), (DWORD)out.size());
    return out;
}

std::vector<wstring> Words(const wstring& query)
{
    std::vector<wstring> words;
    wstring word;
    for (wchar_t c : Fold(query) + L" ")
    {
        if (c != L' ') { word += c; continue; }
        if (!word.empty()) words.push_back(word);
        word.clear();
    }
    return words;
}

bool Matches(const wstring& foldedName, const std::vector<wstring>& words)
{
    for (const wstring& w : words)
    {
        if (w.find_first_of(L"*?") != wstring::npos) { if (!PathMatchSpecW(foldedName.c_str(), w.c_str())) return false; }
        else if (foldedName.find(w) == wstring::npos) return false;
    }
    return !words.empty();
}

wstring SizeText(unsigned long long bytes)
{
    wchar_t text[64] = {};
    StrFormatByteSizeW((LONGLONG)bytes, text, 64);
    return text;
}

wstring DateText(unsigned long long time)
{
    if (!time) return L"";
    FILETIME ft = { (DWORD)time, (DWORD)(time >> 32) };
    SYSTEMTIME utc, local;
    if (!FileTimeToSystemTime(&ft, &utc) || !SystemTimeToTzSpecificLocalTime(nullptr, &utc, &local)) return L"";
    wchar_t date[64] = {}, clock[64] = {};
    GetDateFormatEx(LOCALE_NAME_USER_DEFAULT, DATE_SHORTDATE, &local, nullptr, date, 64, nullptr);
    GetTimeFormatEx(LOCALE_NAME_USER_DEFAULT, TIME_NOSECONDS, &local, nullptr, clock, 64);
    return wstring(date) + L"  " + clock;
}

wstring NumberedName(const wstring& stem, int number, const wstring& extension)
{
    return stem + L" (" + std::to_wstring(number) + L")" + extension;
}

// ---------------------------------------------------------------- types

// "PNG File", as Windows calls it. Asked once for each extension.
static const wstring* TypeName(const wstring& name, DWORD attributes)
{
    static std::mutex lock;
    static std::unordered_map<wstring, std::unique_ptr<wstring>> known;
    const bool folder = attributes & FILE_ATTRIBUTE_DIRECTORY;
    const wstring key = folder ? L"\\" : Extension(name);
    {
        std::lock_guard hold(lock);
        auto found = known.find(key);
        if (found != known.end()) return found->second.get();
    }
    SHFILEINFOW info = {};
    SHGetFileInfoW(folder ? L"folder" : (L"file" + key).c_str(), folder ? FILE_ATTRIBUTE_DIRECTORY : FILE_ATTRIBUTE_NORMAL, &info, sizeof info, SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES);
    std::lock_guard hold(lock);
    auto& slot = known[key];
    if (!slot) slot = std::make_unique<wstring>(info.szTypeName);
    return slot.get();
}

static bool ReadEntry(const WIN32_FIND_DATAW& found, bool hidden, Item& item)
{
    if (!wcscmp(found.cFileName, L".") || !wcscmp(found.cFileName, L"..")) return false;
    const DWORD a = found.dwFileAttributes;
    if ((a & FILE_ATTRIBUTE_HIDDEN) && (!hidden || (a & FILE_ATTRIBUTE_SYSTEM))) return false; // Windows' own files stay out of sight
    item.name = found.cFileName;
    item.attributes = a;
    item.size = a & FILE_ATTRIBUTE_DIRECTORY ? 0 : ((unsigned long long)found.nFileSizeHigh << 32) | found.nFileSizeLow;
    item.modified = ((unsigned long long)found.ftLastWriteTime.dwHighDateTime << 32) | found.ftLastWriteTime.dwLowDateTime;
    return true;
}

DWORD ReadFolder(const wstring& path, bool hidden, std::vector<Item>& items)
{
    WIN32_FIND_DATAW found;
    HANDLE h = FindFirstFileExW(LongPath(Join(path, L"*")).c_str(), FindExInfoBasic, &found, FindExSearchNameMatch, nullptr, FIND_FIRST_EX_LARGE_FETCH);
    if (h == INVALID_HANDLE_VALUE)
    {
        const DWORD error = GetLastError();
        return error == ERROR_FILE_NOT_FOUND ? 0 : error; // an empty drive root has not even "."
    }
    do
    {
        Item item;
        if (!ReadEntry(found, hidden, item)) continue;
        item.type = TypeName(item.name, item.attributes);
        items.push_back(std::move(item));
    } while (FindNextFileW(h, &found));
    const DWORD error = GetLastError();
    FindClose(h);
    return error == ERROR_NO_MORE_FILES ? 0 : error;
}

void SortItems(std::vector<Item>& items, Sort by, bool down)
{
    std::stable_sort(items.begin(), items.end(), [=](const Item& a, const Item& b)
    {
        if (a.Folder() != b.Folder()) return a.Folder(); // folders first, whichever way it is sorted
        int order = 0;
        if (by == Sort::Modified) order = a.modified < b.modified ? -1 : a.modified > b.modified;
        if (by == Sort::Size) order = a.size < b.size ? -1 : a.size > b.size;
        if (by == Sort::Type && a.type && b.type) order = StrCmpLogicalW(a.type->c_str(), b.type->c_str());
        if (order) return down ? order > 0 : order < 0;
        order = StrCmpLogicalW(a.name.c_str(), b.name.c_str());
        return by == Sort::Name && down ? order > 0 : order < 0;
    });
}

// ---------------------------------------------------------------- in the background

void ListInBackground(HWND window, int tab, unsigned serial, const wstring& path, bool hidden, Sort by, bool down)
{
    std::thread([=]
    {
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        auto* answer = new Listing;
        answer->tab = tab;
        answer->serial = serial;
        answer->error = ReadFolder(path, hidden, answer->items);
        SortItems(answer->items, by, down);
        Send(window, WM_LISTED, 0, answer);
        CoUninitialize();
    }).detach();
}

void SearchInBackground(HWND window, int tab, unsigned serial, const wstring& path, const wstring& query, bool hidden, Cancel cancel)
{
    std::thread([=]
    {
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        const std::vector<wstring> words = Words(query);
        std::vector<wstring> now = { L"" }, next; // folders below the searched one, level by level: the nearest results come first
        size_t count = 0;
        auto fresh = [&] { auto* l = new Listing; l->tab = tab; l->serial = serial; l->search = true; l->done = false; return l; };
        Listing* batch = fresh();
        ULONGLONG sent = GetTickCount64();
        while (!now.empty() && !*cancel && count < 20000)
        {
            next.clear();
            for (const wstring& below : now)
            {
                if (*cancel || count >= 20000) break;
                WIN32_FIND_DATAW found;
                HANDLE h = FindFirstFileExW(LongPath(Join(Join(path, below), L"*")).c_str(), FindExInfoBasic, &found, FindExSearchNameMatch, nullptr, FIND_FIRST_EX_LARGE_FETCH);
                if (h == INVALID_HANDLE_VALUE) continue;
                do
                {
                    Item item;
                    if (!ReadEntry(found, hidden, item)) continue;
                    // A link to another folder could lead round in circles.
                    if (item.Folder() && !(item.attributes & FILE_ATTRIBUTE_REPARSE_POINT)) next.push_back(Join(below, item.name));
                    if (!Matches(Fold(item.name), words)) continue;
                    item.where = below;
                    item.type = TypeName(item.name, item.attributes);
                    batch->items.push_back(std::move(item));
                    count++;
                } while (!*cancel && FindNextFileW(h, &found));
                FindClose(h);
                if (!batch->items.empty() && GetTickCount64() - sent > 80)
                {
                    Send(window, WM_LISTED, 0, batch);
                    batch = fresh();
                    sent = GetTickCount64();
                }
            }
            now.swap(next);
        }
        batch->done = true;
        Send(window, WM_LISTED, 0, batch);
        CoUninitialize();
    }).detach();
}

void DrivesInBackground(HWND window)
{
    std::thread([=]
    {
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        SetThreadErrorMode(SEM_FAILCRITICALERRORS, nullptr); // no "insert a disk" box for an empty card reader
        auto* drives = new std::vector<Item>;
        const DWORD mask = GetLogicalDrives();
        for (int i = 0; i < 26; i++)
        {
            if (!(mask & (1u << i))) continue;
            wchar_t root[] = { (wchar_t)(L'A' + i), L':', L'\\', 0 };
            Item drive;
            drive.where = root;
            drive.attributes = FILE_ATTRIBUTE_DIRECTORY;
            SHFILEINFOW info = {};
            SHGetFileInfoW(root, 0, &info, sizeof info, SHGFI_DISPLAYNAME);
            drive.name = info.szDisplayName[0] ? info.szDisplayName : root;
            ULARGE_INTEGER avail, total, free;
            if (GetDiskFreeSpaceExW(root, &avail, &total, &free)) { drive.total = total.QuadPart; drive.free = avail.QuadPart; }
            drives->push_back(std::move(drive));
        }
        Send(window, WM_PLACES, 0, drives);
        CoUninitialize();
    }).detach();
}

// ---------------------------------------------------------------- watching

void Watcher::Start(HWND window, int tab, const wstring& path)
{
    Stop();
    HANDLE folder = CreateFileW(LongPath(path).c_str(), FILE_LIST_DIRECTORY, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, nullptr);
    if (folder == INVALID_HANDLE_VALUE) return;
    DEV_BROADCAST_HANDLE filter = { sizeof filter };
    filter.dbch_devicetype = DBT_DEVTYP_HANDLE;
    filter.dbch_handle = folder;
    notify = RegisterDeviceNotificationW(window, &filter, DEVICE_NOTIFY_WINDOW_HANDLE);
    stop = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    struct Context { HANDLE folder, stop; HWND window; int tab; };
    thread = CreateThread(nullptr, 0, [](void* raw) -> DWORD
    {
        std::unique_ptr<Context> c((Context*)raw);
        OVERLAPPED wait = {};
        wait.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        alignas(DWORD) BYTE buffer[4096]; // the details do not matter, only that something changed
        const DWORD what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
        for (;;)
        {
            ResetEvent(wait.hEvent);
            if (!ReadDirectoryChangesW(c->folder, buffer, sizeof buffer, FALSE, what, nullptr, &wait, nullptr)) break;
            HANDLE either[] = { c->stop, wait.hEvent };
            DWORD got = 0;
            if (WaitForMultipleObjects(2, either, FALSE, INFINITE) == WAIT_OBJECT_0)
            {
                CancelIoEx(c->folder, &wait);
                GetOverlappedResult(c->folder, &wait, &got, TRUE);
                break;
            }
            const bool ok = GetOverlappedResult(c->folder, &wait, &got, FALSE);
            PostMessageW(c->window, WM_CHANGED, c->tab, 0);
            if (!ok) break; // the folder itself is gone
        }
        CloseHandle(wait.hEvent);
        CloseHandle(c->folder);
        return 0;
    }, new Context{ folder, stop, window, tab }, 0, nullptr);
}

void Watcher::Stop()
{
    if (notify) UnregisterDeviceNotification(notify);
    notify = nullptr;
    if (!thread) return;
    SetEvent(stop);
    WaitForSingleObject(thread, 2000);
    CloseHandle(thread);
    CloseHandle(stop);
    thread = stop = nullptr;
}
