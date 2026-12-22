// What the window does: folders and tabs, selecting, keys and mouse, menus, dragging.
#include "window.h"
#include <commctrl.h>
#include <dbt.h>
#include <dwmapi.h>
#include <uxtheme.h>

enum { T_Changed = 1, T_Blink, T_Marquee, T_Hover, T_Notice, T_Update };
enum { M_OpenTab = 1, M_Pin, M_Unpin, M_CopyPath, M_NewFolder, M_Paste, M_Undo, M_SelectAll, M_Hidden, M_Extensions, M_Terminal, M_Details, M_Size, M_Sort = 40, M_Up = 50, M_Down, M_Preview, M_Update, M_Tests };

static bool Down(int key) { return GetKeyState(key) < 0; }

// ---------------------------------------------------------------- the window itself

bool Window::Create(const std::vector<wstring>& open)
{
    settings.Load();
    WNDCLASSEXW about = { sizeof about };
    about.style = CS_DBLCLKS;
    about.lpfnWndProc = Proc;
    about.hInstance = GetModuleHandleW(nullptr);
    about.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    about.hIcon = LoadIconW(about.hInstance, MAKEINTRESOURCEW(1));
    about.lpszClassName = APP_NAME_W L"Window";
    RegisterClassExW(&about);

    // Without a surface of its own the window can let Mica through. Where that is not possible, it is an ordinary one.
    for (DWORD style : { (DWORD)WS_EX_NOREDIRECTIONBITMAP, 0ul })
    {
        CreateWindowExW(style | WS_EX_APPWINDOW, about.lpszClassName, APP_NAME_W, WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 1180, 760, nullptr, nullptr, about.hInstance, this);
        if (!window || !canvas.Create(window)) return false;
        if (!style || canvas.Glass()) break;
        HWND old = window;
        window = nullptr;
        SetWindowLongPtrW(old, GWLP_USERDATA, 0);
        DestroyWindow(old);
    }
    canvas.lost = [this] { pictures.clear(); };
    Dress();

    const float s = canvas.Scale();
    int w = settings.width, h = settings.height;
    const RECT kept = { settings.x, settings.y, settings.x + w, settings.y + h };
    if (w >= 400 && h >= 300 && MonitorFromRect(&kept, MONITOR_DEFAULTTONULL)) SetWindowPos(window, nullptr, settings.x, settings.y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    else SetWindowPos(window, nullptr, 0, 0, (int)(1180 * s), (int)(760 * s), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);

    tips = CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, nullptr, WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, 0, 0, 0, 0, window, nullptr, about.hInstance, nullptr);
    TOOLINFOW tool = { sizeof tool, TTF_SUBCLASS, window, 1, { 0, 0, 32000, 32000 }, nullptr, LPSTR_TEXTCALLBACKW, 0, nullptr };
    SendMessageW(tips, TTM_ADDTOOLW, 0, (LPARAM)&tool);
    if (look.dark) SetWindowTheme(tips, L"DarkMode_Explorer", nullptr);

    StartPictures(window);
    FindPlaces();
    AddClipboardFormatListener(window);
    dropTarget = MakeDropTarget(this);
    RegisterDragDrop(window, dropTarget.Get());

    std::vector<wstring> first = open;
    int show = 0;
    if (first.empty())
    {
        for (const wstring& p : settings.tabs) if (p.empty() || IsFolder(p)) first.push_back(p);
        show = settings.tab;
    }
    if (first.empty()) first.push_back(L"");
    for (const wstring& p : first) AddTab(p, false);
    Show(std::clamp(show, 0, (int)tabs.size() - 1));
    DrivesInBackground(window);
    SweepOldVersions();
    SetTimer(window, T_Update, 5000, nullptr);
    ShowWindow(window, settings.maximized ? SW_SHOWMAXIMIZED : SW_SHOWNORMAL);
    return true;
}

void Window::Dress()
{
    look.Read();
    const BOOL dark = look.dark;
    DwmSetWindowAttribute(window, 20 /*USE_IMMERSIVE_DARK_MODE*/, &dark, sizeof dark);
    const int mica = look.glass ? 2 : 1;
    const bool got = SUCCEEDED(DwmSetWindowAttribute(window, 38 /*SYSTEMBACKDROP_TYPE, Windows 11 22H2*/, &mica, sizeof mica));
    if (look.glass && !(got && canvas.Glass())) { look.glass = false; if (!look.contrast) look.panel = look.dark ? Rgb(0x272727) : Rgb(0xFBFBFB); }
    const MARGINS all = { 0, 0, 0, 32000 }; // up from the bottom: extended from the top, Windows would draw its own three buttons under ours
    if (look.glass) DwmExtendFrameIntoClientArea(window, &all);
    // The menus of Windows follow the light or dark theme only when asked to, through two functions without a name.
    if (HMODULE theme = LoadLibraryExW(L"uxtheme.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32))
    {
        const auto allow = (int(WINAPI*)(int))(void*)GetProcAddress(theme, MAKEINTRESOURCEA(135));
        const auto flush = (void(WINAPI*)())(void*)GetProcAddress(theme, MAKEINTRESOURCEA(136));
        if (allow && flush) { allow(1); flush(); }
    }
    Redraw();
}

LRESULT CALLBACK Window::Proc(HWND h, UINT message, WPARAM w, LPARAM l)
{
    if (message == WM_NCCREATE)
    {
        auto* self = (Window*)((CREATESTRUCTW*)l)->lpCreateParams;
        self->window = h;
        SetWindowLongPtrW(h, GWLP_USERDATA, (LONG_PTR)self);
    }
    auto* self = (Window*)GetWindowLongPtrW(h, GWLP_USERDATA);
    return self ? self->Message(message, w, l) : DefWindowProcW(h, message, w, l);
}

Dot Window::FromScreen(POINT p) const { ScreenToClient(window, &p); return { p.x / canvas.Scale(), p.y / canvas.Scale() }; }

Zone Window::At(Dot p) const
{
    for (size_t i = zones.size(); i--;) if (Contains(zones[i].box, p)) return zones[i];
    return {};
}

LRESULT Window::Message(UINT message, WPARAM w, LPARAM l)
{
    LRESULT answer = 0;
    if (ShellMenuMessage(message, w, l, answer)) return answer;
    const Dot at = { GET_X_LPARAM(l) / canvas.Scale(), GET_Y_LPARAM(l) / canvas.Scale() };
    const auto fromScreen = [&] { return FromScreen({ GET_X_LPARAM(l), GET_Y_LPARAM(l) }); };
    switch (message)
    {
    case WM_NCCALCSIZE:
        if (w)
        {
            RECT& r = ((NCCALCSIZE_PARAMS*)l)->rgrc[0];
            const LONG top = r.top;
            DefWindowProcW(window, message, w, l); // keeps the invisible borders for resizing
            const UINT dpi = GetDpiForWindow(window);
            r.top = top + (IsZoomed(window) ? GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) : 0);
            return 0;
        }
        break;
    case WM_NCHITTEST:
    {
        const LRESULT edge = DefWindowProcW(window, message, w, l);
        if (edge != HTCLIENT && edge != HTCAPTION && edge != HTSYSMENU && edge != HTMINBUTTON && edge != HTMAXBUTTON && edge != HTCLOSE) return edge;
        const Dot p = fromScreen();
        if (looking) return HTCLIENT;
        const Zone z = At(p);
        if (z.hot == Hot::Minimize) return HTMINBUTTON;
        if (z.hot == Hot::Maximize) return HTMAXBUTTON; // Windows 11 shows its snap layouts for this answer
        if (z.hot == Hot::Close) return HTCLOSE;
        if (p.y < 5 && !IsZoomed(window)) return HTTOP;
        return z.hot == Hot::Drag ? HTCAPTION : HTCLIENT;
    }
    case WM_NCMOUSEMOVE:
    {
        Hover(fromScreen());
        TRACKMOUSEEVENT track = { sizeof track, TME_LEAVE | TME_NONCLIENT, window, 0 };
        TrackMouseEvent(&track);
        if (w == HTMINBUTTON || w == HTMAXBUTTON || w == HTCLOSE) return 0;
        break;
    }
    case WM_NCLBUTTONDOWN:
    case WM_NCLBUTTONDBLCLK:
        if (field) Focus(nullptr);
        if (w == HTMINBUTTON || w == HTMAXBUTTON || w == HTCLOSE) { down = At(fromScreen()); return 0; }
        break;
    case WM_NCLBUTTONUP:
        if (w == HTMINBUTTON || w == HTMAXBUTTON || w == HTCLOSE)
        {
            const Hot was = down.hot;
            down = {};
            if (w == HTMINBUTTON && was == Hot::Minimize) ShowWindow(window, SW_MINIMIZE);
            if (w == HTMAXBUTTON && was == Hot::Maximize) ShowWindow(window, IsZoomed(window) ? SW_RESTORE : SW_MAXIMIZE);
            if (w == HTCLOSE && was == Hot::Close) PostMessageW(window, WM_CLOSE, 0, 0);
            return 0;
        }
        break;
    case WM_NCACTIVATE:
        active = w;
        Redraw();
        return DefWindowProcW(window, message, w, -1); // -1: do not paint the old frame
    case WM_GETMINMAXINFO:
        ((MINMAXINFO*)l)->ptMinTrackSize = { (LONG)(620 * canvas.Scale()), (LONG)(400 * canvas.Scale()) };
        return 0;
    case WM_ERASEBKGND: return 1;
    case WM_PAINT:
        ValidateRect(window, nullptr);
        Paint();
        return 0;
    case WM_SIZE:
        if (w != SIZE_MINIMIZED) { canvas.Resize(); Paint(); }
        return 0;
    case WM_DPICHANGED:
    {
        const RECT* r = (RECT*)l;
        SetWindowPos(window, nullptr, r->left, r->top, r->right - r->left, r->bottom - r->top, SWP_NOZORDER | SWP_NOACTIVATE);
        canvas.Resize();
        Redraw();
        return 0;
    }
    case WM_SETTINGCHANGE:
    case WM_THEMECHANGED:
    case WM_DWMCOLORIZATIONCOLORCHANGED:
        Dress();
        break;

    case WM_MOUSEMOVE:
    {
        TRACKMOUSEEVENT track = { sizeof track, TME_LEAVE, window, 0 };
        TrackMouseEvent(&track);
        if (GetCapture() == window) Drag(at); else Hover(at);
        return 0;
    }
    case WM_MOUSELEAVE:
    case WM_NCMOUSELEAVE:
        if (GetCapture() != window) { hot = {}; mouse = { -1, -1 }; Redraw(); }
        return 0;
    case WM_LBUTTONDOWN:
    case WM_LBUTTONDBLCLK: Press(at, message == WM_LBUTTONDBLCLK); return 0;
    case WM_LBUTTONUP: if (GetCapture() == window) Let(at); return 0;
    case WM_CAPTURECHANGED: hold = Hold::None; down = {}; KillTimer(window, T_Marquee); Redraw(); return 0;
    case WM_RBUTTONUP:
    {
        POINT p = { GET_X_LPARAM(l), GET_Y_LPARAM(l) };
        ClientToScreen(window, &p);
        RightClick(at, p);
        return 0;
    }
    case WM_MBUTTONUP:
    {
        const Zone z = At(at);
        if (z.hot == Hot::Tab || z.hot == Hot::TabClose) CloseTab(z.index);
        else if (z.hot == Hot::Place) AddTab(places[z.index].path, false);
        else if (z.hot == Hot::Crumb) AddTab(crumbs[z.index], false);
        else if (z.hot == Hot::List) { const int i = IndexAt(at); if (i >= 0 && Now().items[i].Folder()) Open(i, true); }
        return 0;
    }
    case WM_XBUTTONUP: Step(GET_XBUTTON_WPARAM(w) == XBUTTON1); return TRUE;
    case WM_MOUSEWHEEL:
    {
        const float notches = GET_WHEEL_DELTA_WPARAM(w) / (float)WHEEL_DELTA;
        if (GET_KEYSTATE_WPARAM(w) & MK_CONTROL) { if (fabsf(notches) >= 1) Zoom(notches > 0 ? 1 : -1); return 0; }
        UINT lines = 3;
        SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, &lines, 0);
        ScrollBy(-notches * (lines == WHEEL_PAGESCROLL ? height * .7f : lines * 34.f));
        return 0;
    }
    case WM_SETCURSOR:
        if (LOWORD(l) == HTCLIENT)
        {
            const Hot h = hot.hot;
            LPCWSTR shape = IDC_ARROW;
            if (h == Hot::PlaceEdge || h == Hot::PaneEdge || h == Hot::ColumnEdge) shape = IDC_SIZEWE;
            if (h == Hot::Search || h == Hot::RenameField || (h == Hot::Address && field == &address)) shape = IDC_IBEAM;
            SetCursor(LoadCursorW(nullptr, shape));
            return TRUE;
        }
        break;

    case WM_KEYDOWN:
    case WM_SYSKEYDOWN:
        if (Key(w)) return 0;
        break;
    case WM_CHAR: Type((wchar_t)w); return 0;
    case WM_SYSCHAR: if (w != ' ') return 0; break; // no beep for Alt+D and the like
    case WM_SETFOCUS: Redraw(); return 0;
    case WM_KILLFOCUS: if (field == &rename) EndRename(true); Redraw(); return 0;

    case WM_TIMER:
        if (w == T_Blink) Redraw();
        if (w == T_Update) { SetTimer(window, T_Update, 60 * 60 * 1000, nullptr); UpdateInBackground(window, settings.tests, false); }
        if (w == T_Marquee) { Drag(mouse); }
        if (w == T_Notice) { KillTimer(window, T_Notice); Redraw(); }
        if (w == T_Changed)
        {
            KillTimer(window, T_Changed);
            for (auto& t : tabs) if (t->dirty) { t->dirty = false; if (t->query.empty()) Load(*t, true); }
        }
        if (w == T_Hover) // a drag rests on a tab: show it
        {
            KillTimer(window, T_Hover);
            if (dropping && hot.hot == Hot::Tab && hot.index != current) Show(hot.index);
        }
        return 0;

    case WM_LISTED: { std::unique_ptr<Listing> a((Listing*)l); Listed(*a); return 0; }
    case WM_UPDATED:
    {
        std::unique_ptr<UpdateResult> a((UpdateResult*)l);
        if (a->what == Update::Ready) update = a->version;
        if (a->asked) switch (a->what)
        {
        case Update::Ready: Notice(L"Version " + a->version + L" is ready", true); break;
        case Update::Latest: Notice(L"This is the newest version", true); break;
        case Update::Unreachable: Notice(L"Couldn't reach the updates. Try again later."); break;
        case Update::Refused: Notice(L"The update was damaged on the way, so it was not used."); break;
        case Update::Blocked: Notice(L"Windows did not let the update replace " APP_NAME_W L".exe in its folder."); break;
        }
        Redraw();
        return 0;
    }
    case WM_JOBDONE: { std::unique_ptr<JobResult> a((JobResult*)l); JobDone(*a); return 0; }
    case WM_PLACES:
    {
        std::unique_ptr<std::vector<Item>> a((std::vector<Item>*)l);
        drives = std::move(*a);
        FindPlaces();
        for (auto& t : tabs) if (t->path.empty())
        {
            std::set<wstring> chosen;
            for (const Item& i : t->items) if (i.selected) chosen.insert(i.where);
            t->items = drives;
            for (Item& i : t->items) i.selected = chosen.count(i.where);
            t->focus = std::min(t->focus, (int)t->items.size() - 1);
            t->loading = false;
        }
        Redraw();
        return 0;
    }
    case WM_CHANGED:
        if (Tab* t = Find((int)w)) { t->dirty = true; SetTimer(window, T_Changed, 150, nullptr); }
        return 0;
    case WM_PICTURE:
    {
        std::unique_ptr<Picture> a((Picture*)l);
        pictures[a->key] = { canvas.Bitmap(*a), frame, a->dimensions };
        Redraw();
        return 0;
    }
    case WM_CLIPBOARDUPDATE:
        if (!ClipboardIsOurs()) cut.clear();
        Redraw();
        return 0;
    case WM_DEVICECHANGE:
        if (w == DBT_DEVICEQUERYREMOVE && l && ((DEV_BROADCAST_HDR*)l)->dbch_devicetype == DBT_DEVTYP_HANDLE)
        {
            const HDEVNOTIFY which = ((DEV_BROADCAST_HANDLE*)l)->dbch_hdevnotify;
            for (auto& t : tabs) if (t->watcher.notify == which) t->watcher.Stop(); // let the drive go
        }
        if (w == DBT_DEVICEARRIVAL || w == DBT_DEVICEREMOVECOMPLETE || w == DBT_DEVNODES_CHANGED) DrivesInBackground(window);
        return TRUE;
    case WM_NOTIFY:
        if (((NMHDR*)l)->code == TTN_GETDISPINFOW)
        {
            auto* info = (NMTTDISPINFOW*)l;
            info->lpszText = (LPWSTR)(hot.tip && GetCapture() != window ? hot.tip : L"");
            return 0;
        }
        break;

    case WM_CLOSE:
        if (field == &rename) EndRename(true);
        Remember();
        if (JobsRunning()) // files are still being copied: go out of sight, but finish the work
        {
            closing = true;
            ShowWindow(window, SW_HIDE);
            return 0;
        }
        break;
    case WM_ENDSESSION: if (w) Remember(); return 0;
    case WM_DESTROY:
        if (tips) // not for the window that was only tried out
        {
            RevokeDragDrop(window);
            RemoveClipboardFormatListener(window);
            if (ClipboardIsOurs()) OleFlushClipboard(); // so it can still be pasted after this closes
            for (auto& t : tabs) { if (t->cancel) *t->cancel = true; t->watcher.Stop(); }
            PostQuitMessage(0);
        }
        return 0;
    }
    return DefWindowProcW(window, message, w, l);
}

void Window::Restart()
{
    if (JobsRunning()) { Notice(L"Files are still being copied. Try again when that is done."); return; }
    Remember();
    ShellExecuteW(nullptr, nullptr, OwnPath().c_str(), nullptr, nullptr, SW_SHOWNORMAL);
    DestroyWindow(window);
}

void Window::Remember()
{
    WINDOWPLACEMENT p = { sizeof p };
    GetWindowPlacement(window, &p);
    settings.maximized = p.showCmd == SW_SHOWMAXIMIZED;
    if (!settings.maximized && !IsIconic(window)) GetWindowRect(window, &p.rcNormalPosition);
    settings.x = p.rcNormalPosition.left;
    settings.y = p.rcNormalPosition.top;
    settings.width = p.rcNormalPosition.right - p.rcNormalPosition.left;
    settings.height = p.rcNormalPosition.bottom - p.rcNormalPosition.top;
    settings.tabs.clear();
    for (auto& t : tabs) settings.tabs.push_back(t->path);
    settings.tab = current;
    settings.Save();
}

// ---------------------------------------------------------------- folders and tabs

Tab* Window::Find(int id)
{
    for (auto& t : tabs) if (t->id == id) return t.get();
    return nullptr;
}

wstring Window::PathOf(const Tab& t, const Item& i) const { return t.path.empty() ? i.where : Join(Join(t.path, i.where), i.name); }

wstring Window::TitleOf(const wstring& path) const
{
    if (path.empty()) return L"This PC";
    if (path.size() <= 3) for (const Item& d : drives) if (SamePath(d.where, path)) return d.name;
    return LeafName(path);
}

std::vector<wstring> Window::Selected()
{
    std::vector<wstring> paths;
    const Tab& t = Now();
    for (const Item& i : t.items) if (i.selected) paths.push_back(PathOf(t, i));
    return paths;
}

int Window::Chosen() { return (int)std::count_if(Now().items.begin(), Now().items.end(), [](const Item& i) { return i.selected; }); }

void Window::Go(const wstring& path, bool remember)
{
    if (field == &rename) EndRename(true);
    Tab& t = Now();
    const wstring from = t.path;
    if (remember && !SamePath(path, from)) { t.back.push_back(from); t.next.clear(); }
    t.path = path;
    t.query.clear();
    search.Set(L"", false);
    field = nullptr;
    t.view = settings.ViewFor(path);
    t.items.clear();
    t.focus = t.anchor = -1;
    t.scroll = t.scrollTo = 0;
    t.pick.clear();
    if (!from.empty() && !SamePath(from, path) && Inside(from, path)) // going up: point out where we came from
    {
        wstring child = from;
        while (!Parent(child).empty() && !SamePath(Parent(child), path)) child = Parent(child);
        t.pick.push_back(child);
    }
    t.watcher.Stop();
    if (!path.empty()) t.watcher.Start(window, t.id, path);
    SetWindowTextW(window, (TitleOf(path) + L" - " APP_NAME_W).c_str());
    typed.clear();
    looking = false;
    Load(t);
}

void Window::Step(bool back)
{
    Tab& t = Now();
    auto &from = back ? t.back : t.next, &to = back ? t.next : t.back;
    if (from.empty()) return;
    const wstring path = from.back();
    from.pop_back();
    to.push_back(t.path);
    Go(path, false);
}

void Window::GoUp() { if (!Now().path.empty()) Go(Parent(Now().path)); }

void Window::Load(Tab& t, bool keep)
{
    t.serial++;
    t.loading = true;
    t.fresh = true;
    t.asked = GetTickCount64();
    if (t.cancel) *t.cancel = true;
    t.cancel = std::make_shared<std::atomic<bool>>(false);
    if (!keep) t.error = 0;
    if (t.path.empty())
    {
        t.items = drives;
        t.loading = drives.empty();
        for (Item& i : t.items) for (const wstring& p : t.pick) if (SamePath(i.where, p)) { i.selected = true; t.focus = t.anchor = (int)(&i - t.items.data()); }
        DrivesInBackground(window);
    }
    else if (!t.query.empty()) SearchInBackground(window, t.id, t.serial, t.path, t.query, settings.hidden, t.cancel);
    else ListInBackground(window, t.id, t.serial, t.path, settings.hidden, t.view.sort, t.view.down);
    SetTimer(window, T_Notice, 300, nullptr); // "Opening" shows only when it takes that long
    Redraw();
}

void Window::Listed(Listing& a)
{
    Tab* found = Find(a.tab);
    if (!found || found->serial != a.serial) return;
    Tab& t = *found;
    t.loading = !a.done;
    if (!a.search || t.fresh)
    {
        if (a.search && a.items.empty() && !a.done) return;
        std::set<wstring> chosen;
        wstring focused, anchored;
        for (int i = 0; i < (int)t.items.size(); i++)
        {
            const wstring path = PathOf(t, t.items[i]);
            if (t.items[i].selected) chosen.insert(path);
            if (i == t.focus) focused = path;
            if (i == t.anchor) anchored = path;
        }
        const int was = t.focus;
        t.fresh = false;
        t.error = a.error;
        t.items = std::move(a.items);
        const bool picking = !t.pick.empty();
        std::set<wstring> pick;
        for (wstring p : t.pick) { CharUpperBuffW(p.data(), (DWORD)p.size()); pick.insert(p); }
        t.focus = t.anchor = -1;
        for (int i = 0; i < (int)t.items.size(); i++)
        {
            const wstring path = PathOf(t, t.items[i]);
            wstring upper = path;
            if (picking) CharUpperBuffW(upper.data(), (DWORD)upper.size());
            t.items[i].selected = picking ? pick.count(upper) : chosen.count(path);
            if (picking && t.items[i].selected && t.focus < 0) t.focus = t.anchor = i;
            if (!picking && path == focused) t.focus = i;
            if (!picking && path == anchored) t.anchor = i;
        }
        if (t.focus < 0 && was >= 0 && !t.items.empty()) t.focus = std::min(was, (int)t.items.size() - 1); // what had the focus is gone: stay near it
        t.pick.clear();
        if (&t == &Now())
        {
            if (picking && t.focus >= 0) Reveal(t.focus);
            if (field == &rename && std::none_of(t.items.begin(), t.items.end(), [&](const Item& i) { return PathOf(t, i) == renaming; })) EndRename(false);
            if (!t.renameNext.empty() && t.focus >= 0 && SamePath(PathOf(t, t.items[t.focus]), t.renameNext)) { t.renameNext.clear(); StartRename(t.focus); }
        }
    }
    else t.items.insert(t.items.end(), std::make_move_iterator(a.items.begin()), std::make_move_iterator(a.items.end()));
    Redraw();
}

void Window::Arrange(Tab& t)
{
    const wstring focused = t.focus >= 0 && t.focus < (int)t.items.size() ? PathOf(t, t.items[t.focus]) : L"";
    SortItems(t.items, t.view.sort, t.view.down);
    t.focus = t.anchor = -1;
    for (int i = 0; i < (int)t.items.size() && !focused.empty(); i++) if (PathOf(t, t.items[i]) == focused) t.focus = t.anchor = i;
    if (t.focus >= 0) Reveal(t.focus);
    Redraw();
}

void Window::AddTab(const wstring& path, bool show)
{
    auto t = std::make_unique<Tab>();
    t->id = ++lastTab;
    t->path = path;
    t->view = settings.ViewFor(path);
    if (!path.empty()) t->watcher.Start(window, t->id, path);
    tabs.push_back(std::move(t));
    Load(*tabs.back());
    if (show) Show((int)tabs.size() - 1);
}

void Window::CloseTab(int index)
{
    if (tabs.size() == 1) { PostMessageW(window, WM_CLOSE, 0, 0); return; }
    if (field == &rename) EndRename(true);
    Tab& t = *tabs[index];
    if (t.cancel) *t.cancel = true;
    closed.push_back(t.path);
    tabs.erase(tabs.begin() + index);
    const int next = index < current || current == (int)tabs.size() ? current - 1 : current;
    current = std::clamp(next, 0, (int)tabs.size() - 1);
    Show(current);
}

void Window::Show(int index)
{
    if (field == &rename) EndRename(true);
    current = index;
    field = nullptr;
    looking = false;
    typed.clear();
    search.Set(Now().query, false);
    SetWindowTextW(window, (TitleOf(Now().path) + L" - " APP_NAME_W).c_str());
    Redraw();
}

void Window::Open(int index, bool newTab)
{
    const Tab& t = Now();
    if (index < 0 || index >= (int)t.items.size()) return;
    const Item item = t.items[index];
    const wstring path = PathOf(t, item), target = item.Folder() ? path : LinkTarget(path);
    if (target.empty()) OpenFile(window, path);
    else if (newTab) AddTab(target, false);
    else Go(target);
}

void Window::OpenSelected()
{
    const Tab& t = Now();
    std::vector<int> which;
    for (int i = 0; i < (int)t.items.size(); i++) if (t.items[i].selected) which.push_back(i);
    if (which.size() == 1) { Open(which[0]); return; }
    if (which.size() > 15 && MessageBoxW(window, (L"Open all " + std::to_wstring(which.size()) + L" items?").c_str(), APP_NAME_W, MB_OKCANCEL | MB_ICONQUESTION) != IDOK) return;
    for (int i : which) Open(i, true);
}

void Window::FindPlaces()
{
    places.clear();
    places.push_back({ L"This PC", L"" });
    places.push_back({ .header = true });
    for (const wstring& p : settings.pins) places.push_back({ LeafName(p), p, false, true });
    static const KNOWNFOLDERID* const known[] = { &FOLDERID_Desktop, &FOLDERID_Downloads, &FOLDERID_Documents, &FOLDERID_Pictures, &FOLDERID_Music, &FOLDERID_Videos };
    static const wchar_t* const names[] = { L"Desktop", L"Downloads", L"Documents", L"Pictures", L"Music", L"Videos" };
    for (int i = 0; i < 6; i++) if (const wstring p = KnownFolder(*known[i]); !p.empty()) places.push_back({ names[i], p });
    if (const wstring p = KnownFolder(FOLDERID_SkyDrive); !p.empty() && IsFolder(p)) places.push_back({ L"OneDrive", p });
    places.push_back({ .header = true });
    for (const Item& d : drives) places.push_back({ d.name, d.where, false, false, true });
    places.push_back({ .header = true });
    places.push_back({ L"Recycle Bin", L"::{645FF040-5081-101B-9F08-00AA002F954E}" });
}

void Window::Pin(const wstring& path, bool on)
{
    std::erase_if(settings.pins, [&](const wstring& p) { return SamePath(p, path); });
    if (on) settings.pins.push_back(path);
    settings.Save();
    FindPlaces();
    Redraw();
}

// ---------------------------------------------------------------- selecting

void Window::ClearSelection() { for (Item& i : Now().items) i.selected = false; }

void Window::SelectOnly(int index)
{
    Tab& t = Now();
    ClearSelection();
    if (index < 0 || index >= (int)t.items.size()) { Redraw(); return; }
    t.items[index].selected = true;
    t.focus = t.anchor = index;
    Redraw();
}

void Window::SelectTo(int index, bool add)
{
    Tab& t = Now();
    if (t.anchor < 0) t.anchor = std::max(0, t.focus);
    if (!add) ClearSelection();
    for (int i = std::min(t.anchor, index); i <= std::max(t.anchor, index) && i < (int)t.items.size(); i++) t.items[i].selected = true;
    t.focus = index;
    Redraw();
}

void Window::Move(int index)
{
    Tab& t = Now();
    if (t.items.empty()) return;
    index = std::clamp(index, 0, (int)t.items.size() - 1);
    if (Down(VK_SHIFT)) SelectTo(index, Down(VK_CONTROL));
    else if (Down(VK_CONTROL)) t.focus = index;
    else SelectOnly(index);
    Reveal(index);
}

void Window::Reveal(int index)
{
    Tab& t = Now();
    const Grid g = Measure(t);
    const float top = g.top + (index / g.columns) * g.height, bottom = top + g.height;
    if (top < t.scrollTo) t.scrollTo = top - 4;
    else if (bottom > t.scrollTo + Height(g.area)) t.scrollTo = bottom - Height(g.area) + 4;
    Redraw();
}

int Window::IndexAt(Dot p)
{
    const Tab& t = Now();
    const Grid g = Measure(t);
    if (!Contains(g.area, p)) return -1;
    const float x = p.x - g.area.left - g.left, y = p.y - g.area.top - g.top + t.scroll;
    if (x < 0 || y < 0 || x >= g.columns * g.width) return -1;
    const int index = (int)(y / g.height) * g.columns + (int)(x / g.width);
    return index < (int)t.items.size() ? index : -1;
}

void Window::ScrollBy(float amount) { Now().scrollTo += amount; if (hot.hot == Hot::List) hot.index = -1; Redraw(); }

// ---------------------------------------------------------------- the text fields

void Window::Focus(Field* f)
{
    if (field == &rename && f != &rename) EndRename(true);
    field = f;
    if (f) { const UINT blink = GetCaretBlinkTime(); if (blink && blink != INFINITE) SetTimer(window, T_Blink, blink, nullptr); }
    else KillTimer(window, T_Blink);
    Redraw();
}

void Window::EditAddress() { address.Set(Now().path, true); Focus(&address); }
void Window::EditSearch() { if (Now().path.empty()) return; search.Select(0, (int)search.text.size()); Focus(&search); }

void Window::StartRename(int index)
{
    Tab& t = Now();
    if (index < 0 || index >= (int)t.items.size() || t.path.empty()) return;
    const Item& item = t.items[index];
    const bool whole = item.Folder() || settings.extensions;
    const wstring stem = item.Folder() ? item.name : Stem(item.name);
    rename.Set(whole ? item.name : stem, false);
    rename.Select(0, (int)stem.size()); // the extension stays unless someone means to change it
    renaming = PathOf(t, item);
    Reveal(index);
    Focus(&rename);
}

void Window::EndRename(bool keep)
{
    if (field != &rename) return;
    field = nullptr;
    KillTimer(window, T_Blink);
    const wstring path = renaming, old = LeafName(path);
    renaming.clear();
    Redraw();
    wstring name = rename.text;
    while (!name.empty() && (name.back() == L' ' || name.back() == L'.')) name.pop_back();
    while (!name.empty() && name[0] == L' ') name.erase(0, 1);
    if (!keep || name.empty()) return;
    const Tab& t = Now();
    auto item = std::find_if(t.items.begin(), t.items.end(), [&](const Item& i) { return PathOf(t, i) == path; });
    if (item == t.items.end()) return;
    if (!item->Folder() && !settings.extensions) name += Extension(old);
    if (name == old) return;
    if (!GoodName(name)) { Notice(L"A name can't contain  \\ / : * ? \" < > |"); return; }

    Job job;
    job.kind = JobKind::Rename;
    job.window = window;
    job.paths = { path };
    job.names = { name };
    if (item->selected) // the others get the same name with a number, as in Windows
    {
        int number = 1;
        for (const wstring& p : Selected())
        {
            if (p == path) continue;
            const bool folder = IsFolder(p);
            job.paths.push_back(p);
            job.names.push_back(NumberedName(item->Folder() ? name : Stem(name), number++, folder ? L"" : Extension(LeafName(p))));
        }
    }
    StartJob(job);
}

void Window::SearchChanged()
{
    Tab& t = Now();
    if (t.query == search.text) return;
    const bool was = !t.query.empty();
    t.query = search.text;
    if (Words(t.query).empty()) t.query.clear();
    if (t.query.empty() && !was) return;
    t.scroll = t.scrollTo = 0;
    if (t.query.empty()) t.pick = Selected(); // back in the folder, keep what was found
    ClearSelection();
    t.focus = t.anchor = -1;
    Load(t);
}

// ---------------------------------------------------------------- changing files

void Window::Notice(const wstring& text, bool good)
{
    notice = text;
    noticeGood = good;
    noticeAt = GetTickCount64();
    SetTimer(window, T_Notice, 6100, nullptr);
    Redraw();
}

void Window::NewFolder()
{
    if (Now().path.empty() || !Now().query.empty()) return;
    Job job;
    job.kind = JobKind::NewFolder;
    job.window = window;
    job.folder = Now().path;
    job.names = { L"New folder" };
    StartJob(job);
}

void Window::CopyFiles(bool move)
{
    const std::vector<wstring> paths = Now().path.empty() ? std::vector<wstring>() : Selected();
    if (paths.empty()) return;
    cut.clear();
    if (!PutOnClipboard(paths, move)) { Notice(L"The clipboard is in use by another program. Try again."); return; }
    if (move) cut.insert(paths.begin(), paths.end());
    Redraw();
}

void Window::PasteFiles()
{
    const Tab& t = Now();
    ComPtr<IDataObject> data;
    if (t.path.empty() || FAILED(OleGetClipboard(&data))) return;
    const std::vector<wstring> paths = PathsFrom(data.Get());
    if (paths.empty()) { DropWithWindows(window, data.Get(), t.path); return; }
    bool move = false;
    FORMATETC format = { (CLIPFORMAT)RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT), nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL };
    STGMEDIUM medium = {};
    if (SUCCEEDED(data->GetData(&format, &medium)))
    {
        if (const DWORD* effect = (DWORD*)GlobalLock(medium.hGlobal)) { move = (*effect & DROPEFFECT_MOVE) && !(*effect & DROPEFFECT_COPY); GlobalUnlock(medium.hGlobal); }
        ReleaseStgMedium(&medium);
    }
    if (move && SamePath(Parent(paths[0]), t.path)) return; // cut and pasted in the same place
    Job job;
    job.kind = move ? JobKind::Move : JobKind::Copy;
    job.window = window;
    job.paths = paths;
    job.folder = t.path;
    pasted = move ? GetClipboardSequenceNumber() : 0;
    StartJob(job);
}

void Window::DeleteFiles(bool forever)
{
    if (Now().path.empty()) return;
    Job job;
    job.kind = forever ? JobKind::Destroy : JobKind::Recycle;
    job.window = window;
    job.paths = Selected();
    if (!job.paths.empty()) StartJob(job);
}

void Window::Undo()
{
    if (undo.empty()) { Notice(L"Nothing to undo", true); return; }
    Job job;
    job.kind = JobKind::Undo;
    job.window = window;
    job.undo = undo.back();
    undo.pop_back();
    StartJob(job);
}

void Window::JobDone(JobResult& a)
{
    if (closing && !JobsRunning()) { DestroyWindow(window); return; }
    if (!a.undo.empty()) undo.push_back(a.undo);
    const bool cancelled = a.result == HRESULT_FROM_WIN32(ERROR_CANCELLED) || a.result == (HRESULT)0x80270000 /*COPYENGINE_E_USER_CANCELLED*/;
    if (a.job.kind == JobKind::Undo) Notice(a.stopped || FAILED(a.result) ? L"Not everything could be undone" : L"Undone", !a.stopped && SUCCEEDED(a.result));
    else if (FAILED(a.result) && !cancelled)
    {
        wchar_t text[512] = {};
        FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, nullptr, a.result, 0, text, 512, nullptr);
        for (wchar_t* c = text; *c; c++) if (*c < 32) *c = L' ';
        Notice(text[0] ? text : L"Windows could not do that");
    }
    else if (a.job.kind == JobKind::Recycle && !a.undo.empty()) Notice(std::to_wstring(a.undo.size()) + (a.undo.size() == 1 ? L" item" : L" items") + L" moved to the Recycle Bin. Ctrl+Z brings " + (a.undo.size() == 1 ? L"it" : L"them") + L" back.", true);
    if (a.job.kind == JobKind::Move && pasted && SUCCEEDED(a.result) && !a.stopped && pasted == GetClipboardSequenceNumber()) OleSetClipboard(nullptr); // a cut is pasted once
    if (a.job.kind == JobKind::Move) pasted = 0;

    for (auto& t : tabs)
    {
        if (t->path.empty()) continue;
        std::vector<wstring> here;
        for (const wstring& p : a.made) if (SamePath(Parent(p), t->path)) here.push_back(p);
        if (!here.empty() && t->query.empty())
        {
            t->pick = here;
            if (a.job.kind == JobKind::NewFolder && t.get() == &Now()) t->renameNext = here[0];
        }
        Load(*t, true);
    }
    DrivesInBackground(window);
}

// ---------------------------------------------------------------- views

void Window::SetView(int icons)
{
    Tab& t = Now();
    if (t.path.empty()) return;
    t.view.icons = icons;
    settings.Remember(t.path, t.view);
    if (t.focus >= 0) Reveal(t.focus);
    Redraw();
}

void Window::TogglePreview()
{
    settings.preview = !settings.preview;
    if (Now().focus >= 0 && Chosen()) Reveal(Now().focus); // the files moved to make room
    Redraw();
}

void Window::SetSort(Sort by, bool down)
{
    Tab& t = Now();
    t.view.sort = by;
    t.view.down = down;
    settings.Remember(t.path, t.view);
    Arrange(t);
}

void Window::Zoom(int steps)
{
    static const int sizes[] = { 0, 64, 96, 128, 176, 256 };
    int at = 0;
    while (at < 5 && sizes[at + 1] <= Now().view.icons) at++;
    SetView(sizes[std::clamp(at + steps, 0, 5)]);
}

// ---------------------------------------------------------------- menus

int Window::Popup(const std::vector<MenuLine>& lines, Dot at)
{
    HMENU menu = CreatePopupMenu();
    for (const MenuLine& m : lines) AppendMenuW(menu, m.text.empty() ? MF_SEPARATOR : MF_STRING | (m.checked ? MF_CHECKED : 0) | (m.enabled ? 0 : MF_GRAYED), m.id, m.text.c_str());
    POINT p = { (LONG)(at.x * canvas.Scale()), (LONG)(at.y * canvas.Scale()) };
    ClientToScreen(window, &p);
    const int id = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, window, nullptr);
    DestroyMenu(menu);
    return id;
}

Dot Window::Under(Hot what)
{
    for (const Zone& z : zones) if (z.hot == what) return { z.box.left, z.box.bottom + 2 };
    return mouse;
}

void Window::SortMenu()
{
    const FolderView v = Now().view;
    const int id = Popup({ { M_Sort, L"Name", v.sort == Sort::Name }, { M_Sort + 1, L"Date modified", v.sort == Sort::Modified }, { M_Sort + 2, L"Type", v.sort == Sort::Type }, { M_Sort + 3, L"Size", v.sort == Sort::Size }, {},
        { M_Up, L"Ascending", !v.down }, { M_Down, L"Descending", v.down } }, Under(Hot::Sort));
    if (id >= M_Sort && id < M_Sort + 4) SetSort((Sort)(id - M_Sort), v.down);
    if (id == M_Up || id == M_Down) SetSort(v.sort, id == M_Down);
}

void Window::ViewMenu()
{
    const int now = Now().view.icons;
    const int id = Popup({ { M_Size + 3, L"Extra large icons\tCtrl+Shift+1", now >= 256 }, { M_Size + 2, L"Large icons\tCtrl+Shift+2", now >= 128 && now < 256 }, { M_Size + 1, L"Medium icons\tCtrl+Shift+3", now && now < 128 }, { M_Details, L"Details\tCtrl+Shift+6", !now }, {},
        { M_Preview, L"Preview\tAlt+P", settings.preview }, { M_Hidden, L"Hidden files", settings.hidden }, { M_Extensions, L"File name extensions", settings.extensions } }, Under(Hot::View));
    if (id == M_Details) SetView(0);
    if (id > M_Size && id <= M_Size + 3) SetView(id == M_Size + 3 ? 256 : id == M_Size + 2 ? 176 : 96);
    if (id == M_Preview) TogglePreview();
    if (id == M_Extensions) settings.extensions = !settings.extensions;
    if (id == M_Hidden) { settings.hidden = !settings.hidden; for (auto& t : tabs) Load(*t, true); }
    Redraw();
}

void Window::MoreMenu()
{
    const bool here = !Now().path.empty(), some = here && Chosen();
    const int id = Popup({ { M_Undo, L"Undo\tCtrl+Z", false, !undo.empty() }, { M_SelectAll, L"Select all\tCtrl+A", false, here }, {}, { M_CopyPath, some ? L"Copy as path\tCtrl+Shift+C" : L"Copy this folder's path\tCtrl+Shift+C", false, here }, { M_Terminal, L"Open in Terminal", false, here }, {}, { M_Update, L"Look for updates" }, { M_Tests, L"Test versions", settings.tests }, { 99, APP_NAME_W L" " APP_VERSION_W, false, false } }, Under(Hot::More));
    if (id == M_Undo) Undo();
    if (id == M_SelectAll) { for (Item& i : Now().items) i.selected = true; Redraw(); }
    if (id == M_CopyPath) Key('C' | 0x10000);
    if (id == M_Update) UpdateInBackground(window, settings.tests, true);
    if (id == M_Tests) { settings.tests = !settings.tests; settings.Save(); }
    if (id == M_Terminal)
    {
        const wstring& path = Now().path;
        const wstring args = L"-d \"" + (path.back() == L'\\' ? path + L"." : path) + L"\"";
        if ((INT_PTR)ShellExecuteW(window, nullptr, L"wt.exe", args.c_str(), path.c_str(), SW_SHOWNORMAL) <= 32) ShellExecuteW(window, nullptr, L"powershell.exe", nullptr, path.c_str(), SW_SHOWNORMAL);
    }
}

void Window::FilesMenu(POINT at, bool onItems)
{
    const std::vector<wstring> paths = onItems ? Selected() : std::vector<wstring>();
    const Tab& t = Now();
    if (t.path.empty() && paths.empty()) return;
    std::vector<MenuExtra> extras;
    const bool folder = paths.size() == 1 && IsFolder(paths[0]);
    const bool pinned = folder && std::any_of(settings.pins.begin(), settings.pins.end(), [&](const wstring& p) { return SamePath(p, paths[0]); });
    if (folder) extras = { { M_OpenTab, L"Open in new tab" }, { pinned ? M_Unpin : M_Pin, pinned ? L"Unpin from sidebar" : L"Pin to sidebar" } };
    if (paths.empty())
    {
        extras = { { M_NewFolder, L"New folder" } };
        if (ClipboardHasFiles()) extras.push_back({ M_Paste, L"Paste" });
        if (!undo.empty()) extras.push_back({ M_Undo, L"Undo" });
    }
    const MenuChoice c = ShowShellMenu(window, at, t.path, paths, Down(VK_SHIFT), extras);
    if (c.kind == MenuChoice::Ours)
    {
        if (c.id == M_OpenTab) AddTab(paths[0], false);
        if (c.id == M_Pin || c.id == M_Unpin) Pin(paths[0], c.id == M_Pin);
        if (c.id == M_NewFolder) NewFolder();
        if (c.id == M_Paste) PasteFiles();
        if (c.id == M_Undo) Undo();
    }
    if (c.kind != MenuChoice::Verb) return;
    if (c.verb == L"open") OpenSelected();
    if (c.verb == L"rename") StartRename(Now().focus);
    if (c.verb == L"delete") DeleteFiles(Down(VK_SHIFT));
    if (c.verb == L"cut" || c.verb == L"copy") CopyFiles(c.verb == L"cut");
    if (c.verb == L"paste") { if (folder) Go(paths[0]); PasteFiles(); }
    if (c.verb == L"undo") Undo();
    if (c.verb == L"properties") ShowProperties(window, paths.empty() ? std::vector<wstring>{ t.path } : paths);
}

void Window::PlaceMenu(int index, POINT at)
{
    const Place p = places[index];
    if (p.path.empty()) return;
    const bool bin = p.path[0] == L':';
    std::vector<MenuExtra> extras;
    if (!bin) extras.push_back({ M_OpenTab, L"Open in new tab" });
    if (p.pinned) extras.push_back({ M_Unpin, L"Unpin from sidebar" });
    const MenuChoice c = ShowShellMenu(window, at, L"", { p.path }, Down(VK_SHIFT), extras);
    if (c.id == M_OpenTab) AddTab(p.path, false);
    if (c.id == M_Unpin) Pin(p.path, false);
    if (c.kind != MenuChoice::Verb) return;
    if (c.verb == L"open") { if (bin) OpenFile(window, p.path); else Go(p.path); }
    if (c.verb == L"properties") ShowProperties(window, { p.path });
    if (c.verb == L"copy") PutOnClipboard({ p.path }, false);
}

// ---------------------------------------------------------------- keys

bool Window::Key(WPARAM key)
{
    const bool asked = key & 0x10000; // from a menu, as if Ctrl and Shift were down
    key &= 0xFFFF;
    const bool control = asked || Down(VK_CONTROL), shift = asked || Down(VK_SHIFT), alt = !asked && Down(VK_MENU);
    Tab& t = Now();

    if (looking)
    {
        const int step = key == VK_RIGHT || key == VK_DOWN ? 1 : key == VK_LEFT || key == VK_UP ? -1 : 0;
        if (step && !t.items.empty()) { SelectOnly(std::clamp(t.focus + step, 0, (int)t.items.size() - 1)); Reveal(t.focus); return true; }
        if (key == VK_ESCAPE) { looking = false; Redraw(); return true; }
        if (key == VK_RETURN) { looking = false; Open(t.focus); return true; }
        if (key == VK_SPACE) return false; // closes in Type
        if (key == VK_SHIFT || key == VK_CONTROL || key == VK_MENU) return false;
        looking = false;
    }

    // These work wherever the caret is.
    if (alt && !control) switch (key)
    {
    case VK_LEFT: Step(true); return true;
    case VK_RIGHT: Step(false); return true;
    case VK_UP: GoUp(); return true;
    case 'D': EditAddress(); return true;
    case 'P': TogglePreview(); return true;
    case VK_RETURN: { auto paths = Selected(); if (paths.empty() && !t.path.empty()) paths = { t.path }; if (!paths.empty()) ShowProperties(window, paths); return true; }
    default: return false; // Alt+F4 and the window menu
    }
    if (control && !alt) switch (key)
    {
    case 'T': if (shift) { if (!closed.empty()) { const wstring p = closed.back(); closed.pop_back(); AddTab(p, true); } } else AddTab(L"", true); return true;
    case 'W': CloseTab(current); return true;
    case VK_TAB: Show((current + (shift ? (int)tabs.size() - 1 : 1)) % (int)tabs.size()); return true;
    case 'L': EditAddress(); return true;
    case 'F':
    case 'E': EditSearch(); return true;
    case 'N':
        if (shift) { NewFolder(); return true; }
        {
            const wstring where = L"\"" + (t.path.empty() ? L"::pc" : t.path.back() == L'\\' ? t.path + L"\\" : t.path) + L"\"";
            ShellExecuteW(window, nullptr, OwnPath().c_str(), where.c_str(), nullptr, SW_SHOWNORMAL);
        }
        return true;
    }
    if (key == VK_F3) { EditSearch(); return true; }
    if (key == VK_F4 || key == VK_F6) { EditAddress(); return true; }
    if (key == VK_F5) { Load(t, true); return true; }

    if (field)
    {
        if (key == VK_ESCAPE)
        {
            if (field == &rename) EndRename(false);
            else { if (field == &search) { search.Set(L"", false); SearchChanged(); } Focus(nullptr); }
            return true;
        }
        if (key == VK_RETURN)
        {
            if (field == &rename) EndRename(true);
            else if (field == &search) { Focus(nullptr); if (!t.items.empty() && !Chosen()) SelectOnly(0); }
            else
            {
                const wstring path = ResolveTyped(address.text, t.path);
                if (path.empty()) { Notice(L"Can't find \"" + address.text + L"\""); address.Select(0, (int)address.text.size()); Redraw(); return true; }
                Focus(nullptr);
                if (IsFolder(path)) Go(path);
                else { Go(Parent(path)); Now().pick = { path }; }
            }
            return true;
        }
        if (field == &search && key == VK_DOWN) { Focus(nullptr); if (!t.items.empty()) SelectOnly(0); return true; }
        const bool used = field->Key(window, key);
        if (used && field == &search) SearchChanged();
        Redraw();
        return used;
    }

    const Grid g = Measure(t);
    const int page = std::max(1, (int)(Height(g.area) / g.height) - 1) * g.columns, focus = t.focus, count = (int)t.items.size();
    if (control && shift) switch (key)
    {
    case 'C': { const auto paths = Selected(); wstring text; for (const wstring& p : paths) text += (text.empty() ? L"\"" : L"\r\n\"") + p + L"\""; if (paths.empty()) text = t.path; if (!text.empty() && PutText(window, text)) Notice(L"Path copied", true); return true; }
    case '1': SetView(256); return true;
    case '2': SetView(176); return true;
    case '3': SetView(96); return true;
    case '6': SetView(0); return true;
    }
    if (control && !shift) switch (key)
    {
    case 'A': for (Item& i : t.items) i.selected = true; Redraw(); return true;
    case 'C': CopyFiles(false); return true;
    case 'X': CopyFiles(true); return true;
    case 'V': PasteFiles(); return true;
    case 'Z': Undo(); return true;
    case VK_SPACE: if (focus >= 0) { t.items[focus].selected ^= true; t.anchor = focus; Redraw(); } return true;
    }
    switch (key)
    {
    case VK_UP: Move(focus < 0 ? 0 : focus - g.columns < 0 ? focus : focus - g.columns); return true;
    case VK_DOWN: Move(focus < 0 ? 0 : focus + g.columns < count ? focus + g.columns : g.columns > 1 && focus / g.columns < (count - 1) / g.columns ? count - 1 : focus); return true;
    case VK_LEFT: if (g.columns > 1) Move(focus - 1); return true;
    case VK_RIGHT: if (g.columns > 1) Move(focus + 1); return true;
    case VK_HOME: Move(0); return true;
    case VK_END: Move(count - 1); return true;
    case VK_PRIOR: Move(focus - page); return true;
    case VK_NEXT: Move(focus + page); return true;
    case VK_RETURN: OpenSelected(); return true;
    case VK_BACK: Step(true); return true;
    case VK_F2: if (Chosen()) StartRename(focus >= 0 && t.items[focus].selected ? focus : (int)(std::find_if(t.items.begin(), t.items.end(), [](const Item& i) { return i.selected; }) - t.items.begin())); return true;
    case VK_DELETE: DeleteFiles(shift); return true;
    case VK_ESCAPE: if (!t.query.empty()) { search.Set(L"", false); SearchChanged(); } else { ClearSelection(); Redraw(); } return true;
    case VK_F10:
        if (!shift) return false;
        [[fallthrough]];
    case VK_APPS:
    {
        const bool some = Chosen() > 0 && focus >= 0;
        const Box b = some ? BoxOf(g, t, focus) : g.area;
        POINT p = { (LONG)((b.left + 60) * canvas.Scale()), (LONG)(std::clamp(b.top + 20, g.area.top, g.area.bottom) * canvas.Scale()) };
        ClientToScreen(window, &p);
        FilesMenu(p, some);
        return true;
    }
    }
    return false;
}

void Window::Type(wchar_t c)
{
    if (field)
    {
        if (field == &rename && wcschr(L"\\/:*?\"<>|", c) && c >= 32) { Notice(L"A name can't contain  \\ / : * ? \" < > |"); return; }
        if (field->Char(c) && field == &search) SearchChanged();
        Redraw();
        return;
    }
    Tab& t = Now();
    const ULONGLONG now = GetTickCount64();
    if (now - typedAt > 1000) typed.clear();
    if (c == L' ' && (typed.empty() || looking))
    {
        if (!Down(VK_CONTROL) && t.focus >= 0 && !t.path.empty()) { looking = !looking; if (looking && !Chosen()) SelectOnly(t.focus); Redraw(); }
        return;
    }
    if (c < 32 || c == 127 || t.items.empty()) return;
    typedAt = now;
    typed += c;
    // Typing jumps to the next name that starts with it. The same letter again goes on to the one after.
    const bool again = typed.find_first_not_of(typed[0]) == wstring::npos && typed.size() > 1;
    const wstring want = Fold(again ? typed.substr(0, 1) : typed);
    const int count = (int)t.items.size(), from = std::max(0, t.focus) + (typed.size() == 1 || again ? 1 : 0);
    for (int i = 0; i < count; i++)
    {
        const int at = (from + i) % count;
        if (Fold(t.items[at].name).rfind(want, 0)) continue;
        SelectOnly(at);
        Reveal(at);
        return;
    }
}

// ---------------------------------------------------------------- the mouse

void Window::Hover(Dot at)
{
    mouse = at;
    Zone z = At(at);
    if (z.hot == Hot::List) z.index = IndexAt(at);
    if (z.hot == hot.hot && z.index == hot.index) return;
    if (z.tip != hot.tip) SendMessageW(tips, TTM_POP, 0, 0);
    hot = z;
    Redraw();
}

void Window::Press(Dot at, bool twice)
{
    SetFocus(window);
    Hover(at);
    SetCapture(window);
    down = hot;
    pressed = at;
    hold = Hold::None;
    single = false;
    Tab& t = Now();
    if (field && hot.hot != Hot::RenameField && !(field == &address && hot.hot == Hot::Address) && !(field == &search && (hot.hot == Hot::Search || hot.hot == Hot::SearchClear))) Focus(nullptr);
    switch (hot.hot)
    {
    case Hot::Tab: Show(hot.index); break;
    case Hot::Address:
        if (field != &address) { EditAddress(); break; }
        [[fallthrough]];
    case Hot::RenameField:
    case Hot::Search:
        if (hot.hot == Hot::Search && field != &search) { EditSearch(); if (field != &search) break; }
        if (!field) break;
        field->Press(canvas, at, Down(VK_SHIFT));
        if (twice) field->SelectWord(); else hold = Hold::Text;
        Redraw();
        break;
    case Hot::PlaceEdge: hold = Hold::Sidebar; grab = at.x - settings.sidebar; break;
    case Hot::PaneEdge: hold = Hold::Pane; grab = at.x + settings.pane; break;
    case Hot::ColumnEdge: hold = Hold::Column; grab = at.x + settings.columns[hot.index]; break;
    case Hot::Scroll: hold = Hold::Scroll; grab = at.y; before.clear(); marquee.top = t.scroll; Drag(at); break;
    case Hot::List:
    {
        const int index = pressedIndex = IndexAt(at);
        const bool control = Down(VK_CONTROL), shift = Down(VK_SHIFT);
        const Grid g = Measure(t);
        if (!Contains(g.area, at)) break;
        if (index >= 0 && twice && !control && !shift) { ReleaseCapture(); SelectOnly(index); Open(index); return; }
        // Pressing on a name or on something selected drags it. Pressing beside it draws a selection box.
        bool onName = index >= 0;
        if (index >= 0 && g.details && !t.items[index].selected)
        {
            const Box name = NameBox(g, BoxOf(g, t, index));
            onName = at.x < std::min(name.right, name.left + canvas.Measure(t.items[index].name, Font::Body) + 8);
        }
        hold = onName ? Hold::Item : Hold::Marquee;
        if (index >= 0)
        {
            if (shift) SelectTo(index, control);
            else if (control) { t.items[index].selected ^= true; t.focus = t.anchor = index; }
            else if (t.items[index].selected) { single = true; t.focus = index; }
            else SelectOnly(index);
        }
        else if (!control && !shift) ClearSelection();
        if (hold == Hold::Marquee)
        {
            before.clear();
            if (control || shift) for (int i = 0; i < (int)t.items.size(); i++) if (t.items[i].selected) before.insert(i);
            marquee = { at.x - g.area.left, at.y - g.area.top + t.scroll, at.x - g.area.left, at.y - g.area.top + t.scroll };
        }
        break;
    }
    default: break;
    }
    Redraw();
}

void Window::Drag(Dot at)
{
    mouse = at;
    Tab& t = Now();
    const Grid g = Measure(t);
    const bool moved = fabsf(at.x - pressed.x) > 4 || fabsf(at.y - pressed.y) > 4;
    switch (hold)
    {
    case Hold::Text: if (field) field->Drag(canvas, at); break;
    case Hold::Sidebar: settings.sidebar = std::clamp(at.x - grab, 140.f, std::min(480.f, width * .5f)); break;
    case Hold::Pane: settings.pane = std::clamp(grab - at.x, 200.f, std::min(640.f, width * .5f)); break;
    case Hold::Column: settings.columns[down.index] = std::clamp(grab - at.x, 60.f, 400.f); break;
    case Hold::Scroll:
    {
        const float track = Height(g.area) - 8, size = std::max(32.f, track * Height(g.area) / g.all), room = std::max(1.f, track - size), all = std::max(1.f, g.all - Height(g.area));
        const float thumb = g.area.top + 4 + room * marquee.top / all;
        if (before.empty()) { before.insert(0); if (grab < thumb || grab > thumb + size) marquee.top = std::clamp((grab - g.area.top - 4 - size / 2) / room * all, 0.f, all); } // pressed beside the thumb: it jumps there
        t.scroll = t.scrollTo = std::clamp(marquee.top + (at.y - grab) / room * all, 0.f, all);
        break;
    }
    case Hold::Item: if (moved && !t.path.empty()) { DragOut(); return; } break;
    case Hold::Marquee:
        if (!moved && marquee.left == marquee.right) break;
        SetTimer(window, T_Marquee, 16, nullptr);
        if (at.y < g.area.top + 12) t.scroll = t.scrollTo = std::max(0.f, t.scroll - (g.area.top + 12 - at.y) * .4f);
        if (at.y > g.area.bottom - 12) t.scroll = t.scrollTo = std::min(std::max(0.f, g.all - Height(g.area)), t.scroll + (at.y - g.area.bottom + 12) * .4f);
        marquee.right = std::clamp(at.x, g.area.left, g.area.right) - g.area.left;
        marquee.bottom = std::clamp(at.y, g.area.top, g.area.bottom) - g.area.top + t.scroll;
        Marquee();
        break;
    default:
    {
        const Zone z = At(at);
        const Zone now = z.hot == down.hot && z.index == down.index ? z : Zone{};
        if (hot.hot != now.hot) { hot = now; Redraw(); }
        return;
    }
    }
    Redraw();
}

void Window::Marquee()
{
    Tab& t = Now();
    const Grid g = Measure(t);
    const float l = std::min(marquee.left, marquee.right), r = std::max(marquee.left, marquee.right), a = std::min(marquee.top, marquee.bottom), b = std::max(marquee.top, marquee.bottom);
    const bool toggles = Down(VK_CONTROL);
    for (int i = 0; i < (int)t.items.size(); i++)
    {
        const float x = g.left + (i % g.columns) * g.width, y = g.top + (i / g.columns) * g.height;
        const bool in = x + 4 < r && x + g.width - 4 > l && y + 4 < b && y + g.height - 4 > a, was = before.count(i);
        t.items[i].selected = toggles ? in != was : in || was;
        if (in) t.focus = i;
    }
}

void Window::Let(Dot at)
{
    const Zone was = down;
    const Hold held = hold;
    const bool alone = single;
    const int index = pressedIndex;
    ReleaseCapture(); // clears down and hold
    if (held == Hold::Item && alone && IndexAt(at) == index) SelectOnly(index);
    if (held == Hold::Sidebar || held == Hold::Pane || held == Hold::Column) settings.Save();
    Hover(at);
    const Zone z = At(at);
    if (held == Hold::None && z.hot == was.hot && z.index == was.index) Click(z);
    Redraw();
}

void Window::Click(const Zone& z)
{
    switch (z.hot)
    {
    case Hot::TabClose: CloseTab(z.index); break;
    case Hot::TabAdd: AddTab(L"", true); break;
    case Hot::Back: Step(true); break;
    case Hot::Forward: Step(false); break;
    case Hot::Up: GoUp(); break;
    case Hot::Refresh: Load(Now(), true); break;
    case Hot::Crumb: Go(crumbs[z.index]); break;
    case Hot::SearchClear: search.Set(L"", false); SearchChanged(); Focus(nullptr); break;
    case Hot::New: NewFolder(); break;
    case Hot::Cut: CopyFiles(true); break;
    case Hot::Copy: CopyFiles(false); break;
    case Hot::Paste: PasteFiles(); break;
    case Hot::Rename: Key(VK_F2); break;
    case Hot::Delete: DeleteFiles(Down(VK_SHIFT)); break;
    case Hot::Sort: SortMenu(); break;
    case Hot::View: ViewMenu(); break;
    case Hot::More: MoreMenu(); break;
    case Hot::Preview: TogglePreview(); break;
    case Hot::ViewList: SetView(0); break;
    case Hot::ViewGrid: SetView(176); break;
    case Hot::Look: looking = false; break;
    case Hot::Restart: Restart(); break;
    case Hot::Place:
        if (!places[z.index].path.empty() && places[z.index].path[0] == L':') OpenFile(window, places[z.index].path);
        else Go(places[z.index].path);
        break;
    case Hot::Column:
    {
        const FolderView v = Now().view;
        const Sort by = (Sort)z.index;
        SetSort(by, v.sort == by ? !v.down : by == Sort::Modified || by == Sort::Size); // newest and largest first
        break;
    }
    default: break;
    }
}

void Window::RightClick(Dot at, POINT screen)
{
    Hover(at);
    if (looking) { looking = false; Redraw(); return; }
    if (field && hot.hot != Hot::RenameField) Focus(nullptr);
    if (hot.hot == Hot::Place) PlaceMenu(hot.index, screen);
    if (hot.hot != Hot::List) return;
    const int index = IndexAt(at);
    Tab& t = Now();
    if (index < 0) ClearSelection();
    else if (!t.items[index].selected) SelectOnly(index);
    else t.focus = index;
    Paint(); // the selection should be right before the menu covers it
    FilesMenu(screen, index >= 0);
}

// ---------------------------------------------------------------- dragging files

void Window::DragOut()
{
    ReleaseCapture();
    ComPtr<IDataObject> data = DataFor(Selected());
    if (!data) return;
    dragging = true;
    DWORD effect = 0;
    // Whoever receives the files moves or copies them. Nothing is deleted here, whatever the answer is.
    SHDoDragDrop(window, data.Get(), nullptr, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &effect);
    dragging = false;
}

class DropHere : public IDropTarget
{
public:
    explicit DropHere(Window* w) : owner(w) { CoCreateInstance(CLSID_DragDropHelper, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&helper)); }
    virtual ~DropHere() = default;
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** out) override
    {
        if (id != IID_IUnknown && id != IID_IDropTarget) { *out = nullptr; return E_NOINTERFACE; }
        *out = this;
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return InterlockedIncrement(&count); }
    ULONG STDMETHODCALLTYPE Release() override { const LONG n = InterlockedDecrement(&count); if (!n) delete this; return n; }

    HRESULT STDMETHODCALLTYPE DragEnter(IDataObject* data, DWORD keys, POINTL at, DWORD* effect) override
    {
        what = data;
        paths = PathsFrom(data);
        checked.clear();
        owner->dropping = true;
        *effect = Choose(keys, at, *effect);
        POINT p = { at.x, at.y };
        if (helper) helper->DragEnter(owner->window, data, &p, *effect);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE DragOver(DWORD keys, POINTL at, DWORD* effect) override
    {
        *effect = Choose(keys, at, *effect);
        POINT p = { at.x, at.y };
        if (helper) helper->DragOver(&p, *effect);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE DragLeave() override
    {
        if (helper) helper->DragLeave();
        Finish();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE Drop(IDataObject* data, DWORD keys, POINTL at, DWORD* effect) override
    {
        const DWORD chosen = Choose(keys, at, *effect);
        const wstring folder = owner->dropOn;
        const std::vector<wstring> files = paths;
        POINT p = { at.x, at.y };
        if (helper) helper->Drop(data, &p, chosen);
        Finish();
        // "Moved" would tell the other program to delete its files, while Windows is still busy moving them. So never say that.
        *effect = chosen == DROPEFFECT_COPY ? DROPEFFECT_COPY : DROPEFFECT_NONE;
        if (!chosen || folder.empty()) return S_OK;
        SetForegroundWindow(owner->window);
        if (files.empty()) { DropWithWindows(owner->window, data, folder); return S_OK; }
        Job job;
        job.kind = chosen == DROPEFFECT_MOVE ? JobKind::Move : JobKind::Copy;
        job.window = owner->window;
        job.paths = files;
        job.folder = folder;
        StartJob(job);
        return S_OK;
    }

private:
    void Finish()
    {
        owner->dropping = false;
        owner->dropOn.clear();
        what.Reset();
        paths.clear();
        KillTimer(owner->window, T_Hover);
        owner->Redraw();
    }

    // Which folder is under the mouse, and what letting go there would do.
    DWORD Choose(DWORD keys, POINTL screen, DWORD allowed)
    {
        Window& w = *owner;
        const Dot at = w.FromScreen({ screen.x, screen.y });
        const Zone old = w.hot;
        w.Hover(at);
        const Zone z = w.hot;
        const Tab& t = w.Now();
        if (z.hot == Hot::Tab && (old.hot != z.hot || old.index != z.index)) SetTimer(w.window, T_Hover, 600, nullptr);
        wstring folder;
        if (z.hot == Hot::Tab || z.hot == Hot::TabClose) folder = w.tabs[z.index]->path;
        else if (z.hot == Hot::Crumb) folder = w.crumbs[z.index];
        else if (z.hot == Hot::Place) { folder = w.places[z.index].path; if (!folder.empty() && folder[0] == L':') folder.clear(); }
        else if (z.hot == Hot::List)
        {
            const Grid g = w.Measure(t);
            if (at.y < g.area.top + 24) w.ScrollBy(-14);
            if (at.y > g.area.bottom - 24) w.ScrollBy(14);
            const int index = w.IndexAt(at);
            if (index >= 0 && t.items[index].Folder() && !(w.dragging && t.items[index].selected)) folder = w.PathOf(t, t.items[index]);
            else if (t.query.empty()) folder = t.path;
        }
        DWORD effect = folder.empty() ? DROPEFFECT_NONE : DROPEFFECT_COPY;
        if (effect && !paths.empty())
        {
            const bool control = keys & MK_CONTROL, shift = keys & MK_SHIFT, same = SamePath(Parent(paths[0]), folder);
            if (checked != folder) { checked = folder; near_ = SameVolume(paths[0], folder); }
            if (!control && (shift || near_) && (allowed & DROPEFFECT_MOVE)) effect = DROPEFFECT_MOVE;
            if (effect == DROPEFFECT_MOVE && same) effect = DROPEFFECT_NONE; // it is there already
            for (const wstring& p : paths) if (Inside(folder, p)) effect = DROPEFFECT_NONE; // a folder into itself
        }
        if (!(effect & allowed)) effect = DROPEFFECT_NONE;
        const wstring on = effect ? folder : L"";
        if (on != w.dropOn) { w.dropOn = on; w.Redraw(); }
        return effect;
    }

    Window* owner;
    LONG count = 1;
    ComPtr<IDropTargetHelper> helper;
    ComPtr<IDataObject> what;
    std::vector<wstring> paths;
    wstring checked;
    bool near_ = false;
};

ComPtr<IDropTarget> Window::MakeDropTarget(Window* w)
{
    ComPtr<IDropTarget> target;
    target.Attach(new DropHere(w));
    return target;
}
