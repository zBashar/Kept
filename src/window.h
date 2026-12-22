// The window: tabs, sidebar, address bar, the files and the preview. Painting is in paint.cpp, the rest in window.cpp.
#pragma once
#include "field.h"

struct Tab
{
    int id = 0;
    wstring path; // empty: This PC
    std::vector<wstring> back, next;
    std::vector<Item> items;
    int focus = -1, anchor = -1;
    float scroll = 0, scrollTo = 0;
    FolderView view;
    DWORD error = 0;
    bool loading = false, dirty = false, fresh = false; // fresh: the first answer replaces what is shown
    unsigned serial = 0;
    ULONGLONG asked = 0;
    wstring query;
    Cancel cancel;
    Watcher watcher;
    std::vector<wstring> pick; // select these once they are listed
    wstring renameNext;        // and start renaming this one
};

enum class Hot
{
    None, Drag, Tab, TabClose, TabAdd, Minimize, Maximize, Close,
    Back, Forward, Up, Refresh, Address, Crumb, Search, SearchClear,
    New, Cut, Copy, Paste, Rename, Delete, Sort, View, More, Preview,
    Place, PlaceEdge, List, Column, ColumnEdge, Scroll, PaneEdge, ViewList, ViewGrid, RenameField, Look, Restart
};

struct Zone { Hot hot = Hot::None; int index = -1; Box box = {}; const wchar_t* tip = nullptr; };

struct Place { wstring name, path; bool header = false, pinned = false, drive = false; float full = -1; };

struct Grid // where the files are, for painting as well as for the mouse
{
    Box area = {};   // of the files themselves, without the column titles
    int columns = 1;
    float left = 0, width = 0, height = 0, top = 0, all = 0;
    bool details = true;
};

class Window
{
public:
    bool Create(const std::vector<wstring>& open);
    HWND Handle() const { return window; }

private:
    friend class DropHere;
    static LRESULT CALLBACK Proc(HWND, UINT, WPARAM, LPARAM);
    LRESULT Message(UINT message, WPARAM w, LPARAM l);

    // paint.cpp
    void Paint();
    void PaintTitle();
    void PaintNavigation();
    void PaintTools();
    void PaintPlaces();
    void PaintFiles();
    void PaintRow(int index, const Box& box);
    void PaintTile(int index, const Box& box);
    void PaintDrive(int index, const Box& box);
    void PaintPane();
    void PaintStatus();
    void PaintLook();
    void Button(Hot hot, wchar_t glyph, const Box& box, const wchar_t* tip, bool enabled = true, bool on = false);
    void LabelButton(Hot hot, wchar_t glyph, const wchar_t* label, float& x, float y, const wchar_t* tip, bool arrow);
    void Add(Hot hot, const Box& box, int index = -1, const wchar_t* tip = nullptr) { zones.push_back({ hot, index, box, tip }); }
    ID2D1Bitmap* PictureOf(const wstring& path, const Item* item, float size, bool thumbnail, bool dimensions = false, wstring* text = nullptr);
    void DrawPicture(ID2D1Bitmap* bitmap, const Box& box, float opacity = 1, bool frame = false);
    Grid Measure(const Tab& t);
    Box BoxOf(const Grid& g, const Tab& t, int index) const; // on screen
    Box NameBox(const Grid& g, const Box& item) const;
    std::vector<float> Columns(const Grid& g) const; // where name, modified, type and size start, and the end. Without room some have no width.

    // window.cpp
    Tab& Now() { return *tabs[current]; }
    Tab* Find(int id);
    wstring PathOf(const Tab& t, const Item& i) const;
    wstring TitleOf(const wstring& path) const;
    std::vector<wstring> Selected();
    int Chosen();
    void Go(const wstring& path, bool remember = true);
    void Step(bool back);
    void GoUp();
    void Load(Tab& t, bool keep = false);
    void Listed(Listing& listing);
    void Arrange(Tab& t); // sort again, keeping selection and focus
    void AddTab(const wstring& path, bool show);
    void CloseTab(int index);
    void Show(int index);
    void Open(int index, bool newTab = false);
    void OpenSelected();
    void FindPlaces();
    void Pin(const wstring& path, bool on);

    void SelectOnly(int index);
    void SelectTo(int index, bool add);
    void Move(int index);
    void Reveal(int index);
    void ClearSelection();
    int IndexAt(Dot at);
    void ScrollBy(float amount);

    void Focus(Field* field);
    void EditAddress();
    void EditSearch();
    void StartRename(int index);
    void EndRename(bool keep);
    void SearchChanged();
    void NewFolder();
    void CopyFiles(bool cut);
    void PasteFiles();
    void DeleteFiles(bool forever);
    void Undo();
    void JobDone(JobResult& result);
    void Notice(const wstring& text, bool good = false);
    void Restart();
    void SetView(int icons);
    void TogglePreview();
    void SetSort(Sort by, bool down);
    void Zoom(int steps);

    int Popup(const std::vector<struct MenuLine>& lines, Dot at);
    Dot Under(Hot hot);
    void SortMenu();
    void ViewMenu();
    void MoreMenu();
    void FilesMenu(POINT at, bool onItems);
    void PlaceMenu(int index, POINT at);

    bool Key(WPARAM key);
    void Type(wchar_t c);
    void Press(Dot at, bool twice);
    void Drag(Dot at);
    void Let(Dot at);
    void RightClick(Dot at, POINT screen);
    void Click(const Zone& z);
    void Hover(Dot at);
    void Marquee();
    void DragOut();
    static ComPtr<IDropTarget> MakeDropTarget(Window* w);
    Zone At(Dot p) const;
    Dot FromScreen(POINT p) const;
    void Dress(); // colours, frame and Mica
    void Redraw() { InvalidateRect(window, nullptr, FALSE); }
    void Remember();

    HWND window = nullptr, tips = nullptr;
    Canvas canvas;
    Look look;
    Settings settings;
    std::vector<std::unique_ptr<Tab>> tabs;
    std::vector<wstring> closed;
    int current = 0, lastTab = 0;
    float width = 0, height = 0;

    std::vector<Zone> zones;
    Zone hot, down;
    Dot mouse = {}, pressed = {};
    std::vector<Place> places;
    std::vector<Item> drives;
    std::vector<wstring> crumbs; // the folder behind each part of the address

    Field address, search, rename;
    Field* field = nullptr;
    wstring renaming; // the full path of the file being renamed
    Box renameBox = {};

    enum class Hold { None, Item, Marquee, Scroll, Sidebar, Pane, Column, Text } hold = Hold::None;
    Box marquee = {};         // in the list's own coordinates
    std::set<int> before;     // selected when the marquee started
    float grab = 0;
    int pressedIndex = -1;
    bool single = false;      // a click on one of several selected files selects only it, but not before the button is up

    wstring dropOn;           // the folder a drag is over
    bool dropping = false, dragging = false;
    ComPtr<IDropTarget> dropTarget;

    struct Cached { ComPtr<ID2D1Bitmap> bitmap; ULONGLONG used = 0; wstring dimensions; };
    std::unordered_map<wstring, Cached> pictures;
    std::vector<Wanted> wanted;
    ULONGLONG frame = 0, painted = 0;
    bool moving = false;      // something is still animating

    wstring update;           // a newer version that waits for a restart
    std::vector<UndoList> undo;
    std::set<wstring> cut;
    DWORD pasted = 0;         // the clipboard as it was when a cut was pasted
    wstring notice, typed;
    ULONGLONG noticeAt = 0, typedAt = 0;
    bool noticeGood = false, looking = false, active = true, closing = false;
};

struct MenuLine { int id = 0; wstring text; bool checked = false, enabled = true; };
