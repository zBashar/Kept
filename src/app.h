// Shared by every file: Windows headers, small helpers, and what a file, a folder listing and a file job look like.
#pragma once
#define NOMINMAX
#include <windows.h>
#include <windowsx.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <shlwapi.h>
#include <shlguid.h>
#include <wrl/client.h>
#include <algorithm>
#include <cmath>
#include <atomic>
#include <functional>
#include <map>
#include <memory>
#include <set>
#include <string>
#include <unordered_map>
#include <vector>
#include "version.h"

using std::wstring;
using Microsoft::WRL::ComPtr;

// Messages from the background threads to the window. lParam owns what it points to.
enum : UINT
{
    WM_LISTED = WM_APP + 1, // Listing*
    WM_CHANGED,             // wParam: the tab whose folder changed on disk
    WM_PICTURE,             // Picture*
    WM_JOBDONE,             // JobResult*
    WM_PLACES,              // std::vector<Item>*, the drives
    WM_UPDATED,             // UpdateResult*
};

template <class T> void Send(HWND window, UINT message, WPARAM w, T* data)
{
    if (!PostMessageW(window, message, w, (LPARAM)data)) delete data;
}

// ---------------------------------------------------------------- files (files.cpp)

struct Item
{
    wstring name;            // what is shown, with the extension
    wstring where;           // search results: the folder below the searched one. Drives: the root, such as C:\.
    DWORD attributes = 0;
    unsigned long long size = 0, modified = 0; // modified is a FILETIME as one number
    unsigned long long total = 0, free = 0;    // drives only
    const wstring* type = nullptr;             // "PNG File", owned by the type cache
    bool selected = false;

    bool Folder() const { return attributes & FILE_ATTRIBUTE_DIRECTORY; }
    bool Hidden() const { return attributes & FILE_ATTRIBUTE_HIDDEN; }
    // The contents live in the cloud: reading them would start a download.
    bool InCloud() const { return attributes & (FILE_ATTRIBUTE_OFFLINE | 0x00400000 /*RECALL_ON_DATA_ACCESS*/ | 0x00040000 /*RECALL_ON_OPEN*/); }
};

enum class Sort { Name, Modified, Type, Size };

struct Listing
{
    int tab = 0;
    unsigned serial = 0; // answers to an older question are thrown away
    DWORD error = 0;
    bool search = false, done = true;
    std::vector<Item> items;
};

using Cancel = std::shared_ptr<std::atomic<bool>>;

wstring Join(const wstring& folder, const wstring& name);
wstring Parent(const wstring& path);   // "" above a drive or a network share
wstring LeafName(const wstring& path); // "C:\" stays "C:\"
wstring Extension(const wstring& name); // lower case with the dot, "" for none
wstring Stem(const wstring& name);
wstring LongPath(const wstring& path); // the form that has no length limit
bool SamePath(const wstring& a, const wstring& b);
bool Inside(const wstring& path, const wstring& folder); // the same, or somewhere below
bool IsFolder(const wstring& path);
bool SameVolume(const wstring& a, const wstring& b);
bool GoodName(const wstring& name);
wstring Fold(const wstring& text); // for searching: no capitals, no Arabic vowel marks, one form of alef
bool Matches(const wstring& foldedName, const std::vector<wstring>& words);
std::vector<wstring> Words(const wstring& query);
wstring SizeText(unsigned long long bytes);
wstring DateText(unsigned long long time);
wstring NumberedName(const wstring& stem, int number, const wstring& extension);

DWORD ReadFolder(const wstring& path, bool hidden, std::vector<Item>& items);
void SortItems(std::vector<Item>& items, Sort by, bool down);
void ListInBackground(HWND window, int tab, unsigned serial, const wstring& path, bool hidden, Sort by, bool down);
void SearchInBackground(HWND window, int tab, unsigned serial, const wstring& path, const wstring& query, bool hidden, Cancel cancel);
void DrivesInBackground(HWND window);

// Tells the window when something in a folder changes.
class Watcher
{
public:
    ~Watcher() { Stop(); }
    void Start(HWND window, int tab, const wstring& path);
    void Stop();
    HDEVNOTIFY notify = nullptr; // so a USB drive can still be ejected while it is open here
private:
    HANDLE thread = nullptr, stop = nullptr;
};

// ---------------------------------------------------------------- pictures (pictures.cpp)

struct Picture // an icon or a thumbnail, as pixels
{
    wstring key;
    int width = 0, height = 0;
    std::vector<BYTE> pixels; // BGRA, premultiplied. Empty: there is none.
    wstring dimensions;       // "1920 x 1080", only for the preview
};

struct Wanted
{
    wstring key, path;
    int size = 0;
    bool thumbnail = false, inCloud = false, folder = false, byType = false, dimensions = false;
    DWORD attributes = 0;
};

void StartPictures(HWND window);
void WantPictures(std::vector<Wanted> list); // replaces the list before it, so what is on screen comes first

// ---------------------------------------------------------------- file jobs (jobs.cpp)

enum class JobKind { Copy, Move, Recycle, Destroy, Rename, NewFolder, Undo };

struct UndoStep
{
    enum Kind { Rename, MoveBack, Remove, Restore } kind = Rename;
    wstring path;          // where it is now
    wstring folder, name;  // where it was
    std::shared_ptr<ITEMIDLIST> bin; // its place in the Recycle Bin
};
using UndoList = std::vector<UndoStep>;

struct Job
{
    JobKind kind = JobKind::Copy;
    HWND window = nullptr;
    std::vector<wstring> paths;
    wstring folder;             // copy, move and new folder: into here
    std::vector<wstring> names; // rename: one for each path. New folder: the one name
    UndoList undo;
    bool quiet = false; // tests only: no windows, and yes to every question
};

struct JobResult
{
    Job job;
    HRESULT result = S_OK;
    bool stopped = false;       // the person pressed cancel, or something was skipped
    std::vector<wstring> made;  // new full paths, to select them
    UndoList undo;              // how to take this job back
};

HRESULT RunJob(const Job& job, JobResult& result); // on a thread with COM started
void StartJob(Job job);                            // in the background, answers with WM_JOBDONE
int JobsRunning();

// ---------------------------------------------------------------- Windows shell (shell.cpp)

ComPtr<IShellItemArray> ShellItems(const std::vector<wstring>& paths);
ComPtr<IDataObject> DataFor(const std::vector<wstring>& paths);
std::vector<wstring> PathsFrom(IDataObject* data);
bool PutOnClipboard(const std::vector<wstring>& paths, bool cut);
bool ClipboardHasFiles();
bool ClipboardIsOurs(); // what was cut or copied here is still what would be pasted
bool PutText(HWND window, const wstring& text);
wstring TextFromClipboard(HWND window);
void OpenFile(HWND window, const wstring& path);
void ShowProperties(HWND window, const std::vector<wstring>& paths);
wstring ResolveTyped(const wstring& typed, const wstring& current); // what someone typed in the address bar, "" if nothing is there
wstring LinkTarget(const wstring& path); // the folder a shortcut points to, or ""
bool DropWithWindows(HWND window, IDataObject* data, const wstring& folder); // for things that are not plain files

// The right-click menu of Windows, with everything other programs add to it.
struct MenuChoice { enum Kind { Nothing, Ours, Verb, Done } kind = Nothing; int id = 0; wstring verb; };
struct MenuExtra { int id; const wchar_t* text; }; // id 0: a line
MenuChoice ShowShellMenu(HWND window, POINT at, const wstring& folder, const std::vector<wstring>& paths, bool more, const std::vector<MenuExtra>& extras);
bool ShellMenuMessage(UINT message, WPARAM w, LPARAM l, LRESULT& result);

// ---------------------------------------------------------------- updates (update.cpp)

enum class Update { Latest, Ready, Unreachable, Refused, Blocked };
struct UpdateResult { Update what = Update::Latest; wstring version; bool asked = false; };
bool Newer(const wstring& candidate, const wstring& current);
std::string Sha256(const std::string& data);
Update UpdateFrom(const std::vector<wstring>& places, const wstring& exe, const wstring& current, wstring& version);
void UpdateInBackground(HWND window, bool tests, bool asked);
void SweepOldVersions();
wstring OwnPath();

// ---------------------------------------------------------------- settings (settings.cpp)

struct FolderView { int icons = 0; Sort sort = Sort::Name; bool down = false; }; // icons 0: the details list

struct Settings
{
    int x = CW_USEDEFAULT, y = CW_USEDEFAULT, width = 0, height = 0;
    bool maximized = false, hidden = false, extensions = true, preview = false;
    bool tests = true; // test versions too. On until there is a first real release.
    float sidebar = 220, pane = 300, columns[3] = { 150, 140, 90 }; // modified, type, size
    FolderView view; // for folders that have none of their own
    std::vector<wstring> pins, tabs;
    int tab = 0;
    std::map<wstring, FolderView> folders;

    void Load();
    void Save() const;
    FolderView ViewFor(const wstring& path) const;
    void Remember(const wstring& path, const FolderView& view);
};
wstring SettingsFile();
wstring KnownFolder(REFKNOWNFOLDERID id);
