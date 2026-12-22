// What the window looks like. Everything drawn that can be clicked is also noted as a Zone.
#include "window.h"

constexpr auto Center = DWRITE_TEXT_ALIGNMENT_CENTER;
constexpr auto Right = DWRITE_TEXT_ALIGNMENT_TRAILING;

// ---------------------------------------------------------------- pictures

static bool OwnIcon(const wstring& name) // files that bring their own icon instead of the one of their kind
{
    static const std::set<wstring> kinds = { L".exe", L".lnk", L".ico", L".url", L".cur", L".ani", L".scr", L".msc", L".appref-ms", L".library-ms" };
    return kinds.count(Extension(name));
}

ID2D1Bitmap* Window::PictureOf(const wstring& path, const Item* item, float size, bool thumbnail, bool dimensions, wstring* text)
{
    Wanted want;
    want.size = (int)lround(size * canvas.Scale());
    want.path = path;
    want.thumbnail = thumbnail;
    want.dimensions = dimensions;
    want.folder = !item || item->Folder();
    want.inCloud = item && item->InCloud();
    const bool drive = !item || item->name.empty() || path.size() <= 3;
    want.byType = !thumbnail && !drive && (item->Folder() ? !(item->attributes & (FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_SYSTEM)) : !OwnIcon(item->name) || want.inCloud);
    if (want.byType)
    {
        const wstring kind = item->Folder() ? L"folder" : L"file" + Extension(item->name);
        want.path = L"C:\\" + kind;
        want.key = L"kind|" + kind + (item->Folder() ? L"\\" : L"") + L"|" + std::to_wstring(want.size);
    }
    else want.key = path + L"|" + (item ? std::to_wstring(item->modified) + L"|" + std::to_wstring(item->size) : L"") + L"|" + std::to_wstring(want.size) + (thumbnail ? L"t" : L"i") + (dimensions ? L"d" : L"");

    auto found = pictures.find(want.key);
    if (found != pictures.end())
    {
        found->second.used = frame;
        if (text) *text = found->second.dimensions;
        return found->second.bitmap.Get();
    }
    wanted.push_back(want);
    return nullptr;
}

// In the middle of the box, never larger than it really is.
void Window::DrawPicture(ID2D1Bitmap* bitmap, const Box& box, float opacity, bool frameIt)
{
    if (!bitmap) return;
    const D2D1_SIZE_U real = bitmap->GetPixelSize();
    const float s = canvas.Scale(), w0 = real.width / s, h0 = real.height / s, fit = std::min({ 1.f, Width(box) / w0, Height(box) / h0 });
    const float w = w0 * fit, h = h0 * fit;
    auto snap = [s](float v) { return roundf(v * s) / s; };
    const float x = snap(box.left + (Width(box) - w) / 2), y = snap(box.top + (Height(box) - h) / 2);
    canvas.Image(bitmap, { x, y, x + w, y + h }, opacity);
    if (frameIt) canvas.Stroke({ x, y, x + w, y + h }, look.line);
}

// ---------------------------------------------------------------- pieces

void Window::Button(Hot what, wchar_t glyph, const Box& box, const wchar_t* tip, bool enabled, bool on)
{
    const bool over = enabled && hot.hot == what, held = over && down.hot == what;
    if (held || over || on) canvas.Fill(box, held ? look.press : look.hover, Size::radius);
    canvas.Icon(glyph, box, 16, !enabled ? look.faint : on ? look.accent : look.text);
    if (enabled) Add(what, box, -1, tip);
}

void Window::LabelButton(Hot what, wchar_t glyph, const wchar_t* label, float& x, float y, const wchar_t* tip, bool arrow)
{
    const float text = canvas.Measure(label, Font::Body), w = 34 + text + (arrow ? 24 : 10);
    const Box box = { x, y, x + w, y + Size::button };
    if (hot.hot == what) canvas.Fill(box, down.hot == what ? look.press : look.hover, Size::radius);
    canvas.Icon(glyph, { x + 4, y, x + 32, y + Size::button }, 16, what == Hot::New ? look.accent : look.text);
    canvas.Text(label, { x + 34, y, x + 36 + text, y + Size::button }, Font::Body, look.text);
    if (arrow) canvas.Icon(Glyph::ChevronDown, { box.right - 24, y, box.right - 4, y + Size::button }, 9, look.dim);
    Add(what, box, -1, tip);
    x = box.right + 4;
}

// ---------------------------------------------------------------- the whole window

void Window::Paint()
{
    RECT r;
    GetClientRect(window, &r);
    if (r.right <= 0 || r.bottom <= 0 || tabs.empty()) return;
    width = r.right / canvas.Scale();
    height = r.bottom / canvas.Scale();
    const ULONGLONG now = GetTickCount64();
    const float passed = moving ? std::min(.05f, (now - painted) / 1000.f) : .016f;
    painted = now;
    moving = false;
    frame++;
    if (!canvas.Begin(look.glass ? Color{ 0, 0, 0, 0 } : look.base)) return;
    zones.clear();
    wanted.clear();

    Tab& t = Now();
    const Grid g = Measure(t);
    const float most = std::max(0.f, g.all - Height(g.area));
    t.scrollTo = std::clamp(t.scrollTo, 0.f, most);
    const float left = t.scrollTo - t.scroll;
    if (fabsf(left) < .5f) t.scroll = t.scrollTo;
    else { t.scroll += left * (1 - expf(-passed * 22)); moving = true; }
    t.scroll = std::clamp(t.scroll, 0.f, most);

    PaintTitle();
    PaintNavigation();
    PaintTools();
    PaintPlaces();
    PaintFiles();
    if (settings.preview) PaintPane();
    PaintStatus();
    if (looking) PaintLook();
    canvas.End();

    WantPictures(wanted);
    if (pictures.size() > 1500) // forget the ones that have not been on screen for longest
    {
        std::vector<ULONGLONG> ages;
        for (auto& p : pictures) ages.push_back(p.second.used);
        std::nth_element(ages.begin(), ages.begin() + ages.size() / 2, ages.end());
        const ULONGLONG old = std::min(ages[ages.size() / 2], frame - 1);
        std::erase_if(pictures, [&](auto& p) { return p.second.used <= old; });
    }
    if (moving) Redraw();
}

void Window::PaintTitle()
{
    Add(Hot::Drag, { 0, 0, width, Size::title });
    const float room = width - 3 * Size::caption - 56, each = std::clamp(room / tabs.size(), Size::tabLeast, Size::tab);
    float x = 8;
    for (int i = 0; i < (int)tabs.size(); i++)
    {
        const Tab& t = *tabs[i];
        const Box box = { x, 8, std::min(x + each, 8 + room), Size::title };
        if (Width(box) < 40) break;
        const bool on = i == current, over = (hot.hot == Hot::Tab || hot.hot == Hot::TabClose) && hot.index == i;
        canvas.Push(box);
        if (on) canvas.Fill({ box.left, box.top, box.right, box.bottom + 8 }, look.bar, Size::panelRadius);
        else if (over) canvas.Fill(Inset(box, 2, 2), look.hover, Size::radius + 2);
        canvas.Pop();
        if (!on && i + 1 != current && !over && i + 1 < (int)tabs.size()) canvas.Line({ box.right, 18 }, { box.right, 32 }, look.line);
        DrawPicture(PictureOf(t.path.empty() ? L"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}" : t.path, nullptr, 16, false), { x + 10, 17, x + 26, 33 });
        canvas.Text(t.query.empty() ? TitleOf(t.path) : L"Search: " + t.query, { x + 34, 8, box.right - 34, Size::title }, Font::Small, on ? look.text : look.dim);
        Add(Hot::Tab, box, i);
        const Box close = { box.right - 30, 13, box.right - 6, 37 };
        if (hot.hot == Hot::TabClose && hot.index == i) canvas.Fill(close, look.hover, Size::radius);
        if (on || over) { canvas.Icon(Glyph::Close, close, 10, look.dim); Add(Hot::TabClose, close, i, L"Close tab (Ctrl+W)"); }
        x = box.right;
    }
    Button(Hot::TabAdd, Glyph::Add, { x + 6, 10, x + 36, 40 }, L"New tab (Ctrl+T)");

    // The three buttons on the right are drawn here, but answer as the ones of Windows do, snap layouts included.
    const struct { Hot what; wchar_t glyph; } caption[] = { { Hot::Minimize, Glyph::Minimize }, { Hot::Maximize, IsZoomed(window) ? Glyph::Restore : Glyph::Maximize }, { Hot::Close, Glyph::CloseWindow } };
    for (int i = 0; i < 3; i++)
    {
        const Box box = { width - (3 - i) * Size::caption, 0, width - (2 - i) * Size::caption, 34 };
        const bool over = hot.hot == caption[i].what, red = over && caption[i].what == Hot::Close;
        if (over) canvas.Fill(box, red ? Rgb(0xC42B1C) : look.hover);
        canvas.Icon(caption[i].glyph, box, 10, red ? Rgb(0xFFFFFF) : active ? look.text : look.faint);
        Add(caption[i].what, box);
    }
}

void Window::PaintNavigation()
{
    const Tab& t = Now();
    const float top = Size::title, y = top + 8;
    canvas.Fill({ 0, top, width, top + Size::nav }, look.bar);
    canvas.Line({ 0, top + Size::nav - .5f }, { width, top + Size::nav - .5f }, look.line);
    float x = 8;
    auto next = [&] { const Box b = { x, y, x + 36, y + Size::button }; x += 38; return b; };
    Button(Hot::Back, Glyph::Back, next(), L"Back (Alt+Left)", !t.back.empty());
    Button(Hot::Forward, Glyph::Forward, next(), L"Forward (Alt+Right)", !t.next.empty());
    Button(Hot::Up, Glyph::Up, next(), L"Up one level (Alt+Up)", !t.path.empty());
    Button(Hot::Refresh, Glyph::Refresh, next(), L"Refresh (F5)");

    const float searchWidth = std::clamp(width * .24f, 150.f, 320.f);
    const Box bar = { x + 6, y, width - searchWidth - 20, y + Size::button }, find = { width - searchWidth - 10, y, width - 10, y + Size::button };
    auto frameOf = [&](const Box& b, bool on, bool over)
    {
        canvas.Fill(b, on ? look.card : over ? look.hover : look.field, Size::radius);
        canvas.Stroke(b, look.fieldLine, Size::radius);
        if (!on) return;
        canvas.Push({ b.left, b.bottom - 2, b.right, b.bottom });
        canvas.Fill(b, look.accent, Size::radius);
        canvas.Pop();
    };

    frameOf(bar, field == &address, hot.hot == Hot::Address);
    Add(Hot::Address, bar, -1);
    if (field == &address) address.Draw(canvas, look, Inset(bar, 12, 1), Font::Body, look.text, active);
    else
    {
        struct Part { wstring name, path; float w; };
        std::vector<Part> parts;
        for (wstring p = t.path; !p.empty(); p = Parent(p)) parts.insert(parts.begin(), Part{ TitleOf(p), p, 0 });
        parts.insert(parts.begin(), Part{ L"This PC", L"", 0 });
        float all = 0;
        for (Part& p : parts) all += p.w = std::min(canvas.Measure(p.name, Font::Body) + 14, 260.f) + 18;
        size_t first = 0;
        while (first + 1 < parts.size() && all > Width(bar) - 40) all -= parts[first++].w; // the nearest folders matter most
        float at = bar.left + 6;
        if (first) { canvas.Text(L"\x2026", { at, bar.top, at + 20, bar.bottom }, Font::Body, look.dim, Center); at += 20; }
        crumbs.clear();
        for (size_t i = first; i < parts.size(); i++)
        {
            const bool last = i + 1 == parts.size();
            const Box b = { at, bar.top + 3, std::min(at + parts[i].w - 18, bar.right - 6), bar.bottom - 3 };
            const int index = (int)crumbs.size();
            crumbs.push_back(parts[i].path);
            const bool drop = dropping && !dropOn.empty() && SamePath(dropOn, parts[i].path);
            if ((hot.hot == Hot::Crumb && hot.index == index) || drop) canvas.Fill(b, drop ? look.selected : look.hover, Size::radius);
            canvas.Text(parts[i].name, Inset(b, 7, 0), Font::Body, last ? look.text : look.dim);
            Add(Hot::Crumb, b, index);
            at = b.right;
            if (!last) canvas.Icon(Glyph::ChevronRight, { at, bar.top, at + 18, bar.bottom }, 8, look.faint);
            at += 18;
        }
    }

    frameOf(find, field == &search, hot.hot == Hot::Search);
    Add(Hot::Search, find);
    search.Draw(canvas, look, { find.left + 12, find.top + 1, find.right - 34, find.bottom - 1 }, Font::Body, look.text, field == &search && active, t.path.empty() ? L"Open a folder to search" : L"Search " + TitleOf(t.path));
    const Box right = { find.right - 32, find.top + 3, find.right - 4, find.bottom - 3 };
    if (search.text.empty()) canvas.Icon(Glyph::Search, right, 14, look.dim);
    else Button(Hot::SearchClear, Glyph::Close, right, L"Clear (Esc)");
}

void Window::PaintTools()
{
    const Tab& t = Now();
    const float top = Size::title + Size::nav, y = top + 6;
    const bool here = !t.path.empty(), some = here && std::any_of(t.items.begin(), t.items.end(), [](const Item& i) { return i.selected; });
    float x = 8;
    if (here)
    {
        LabelButton(Hot::New, Glyph::New, L"New folder", x, y, L"New folder (Ctrl+Shift+N)", false);
        canvas.Line({ x + 4, y + 6 }, { x + 4, y + 26 }, look.line);
        x += 12;
        const struct { Hot what; wchar_t glyph; const wchar_t* tip; bool on; } tools[] = {
            { Hot::Cut, Glyph::Cut, L"Cut (Ctrl+X)", some }, { Hot::Copy, Glyph::Copy, L"Copy (Ctrl+C)", some }, { Hot::Paste, Glyph::Paste, L"Paste (Ctrl+V)", ClipboardHasFiles() },
            { Hot::Rename, Glyph::Rename, L"Rename (F2)", some }, { Hot::Delete, Glyph::Delete, L"Move to the Recycle Bin (Delete)", some } };
        for (const auto& tool : tools)
        {
            Button(tool.what, tool.glyph, { x, y, x + 36, y + Size::button }, tool.tip, tool.on);
            x += 40;
        }
        canvas.Line({ x + 4, y + 6 }, { x + 4, y + 26 }, look.line);
        x += 12;
        LabelButton(Hot::Sort, Glyph::Sort, L"Sort", x, y, nullptr, true);
        LabelButton(Hot::View, Glyph::View, L"View", x, y, nullptr, true);
    }
    Button(Hot::More, Glyph::More, { x, y, x + 36, y + Size::button }, L"More");
    Button(Hot::Preview, Glyph::Pane, { width - 46, y, width - 10, y + Size::button }, L"Preview (Alt+P)", true, settings.preview);
}

void Window::PaintPlaces()
{
    const float top = Size::title + Size::nav + Size::tools, bottom = height - Size::status;
    canvas.Push({ 0, top, settings.sidebar, bottom });
    float y = top + 4;
    for (int i = 0; i < (int)places.size(); i++)
    {
        const Place& p = places[i];
        if (p.header) { canvas.Line({ 16, y + 8 }, { settings.sidebar - 12, y + 8 }, look.line); y += 17; continue; }
        const Box box = { 8, y, settings.sidebar - 4, y + Size::place - 2 };
        const bool on = SamePath(p.path, Now().path), drop = dropping && !p.path.empty() && SamePath(dropOn, p.path);
        if (drop) canvas.Fill(box, look.selected, Size::radius);
        else if (on || (hot.hot == Hot::Place && hot.index == i)) canvas.Fill(box, look.hover, Size::radius);
        if (on) canvas.Fill({ 8, y + 7, 11, y + 23 }, look.accent, 1.5f);
        DrawPicture(PictureOf(p.path.empty() ? L"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}" : p.path, nullptr, 16, false), { 20, y + 7, 36, y + 23 });
        canvas.Text(p.name, { 46, y, box.right - (p.pinned ? 26 : 8), y + 30 }, Font::Body, look.text);
        if (p.pinned) canvas.Icon(Glyph::Pin, { box.right - 24, y, box.right - 6, y + 30 }, 10, look.faint);
        Add(Hot::Place, box, i);
        y += Size::place;
    }
    canvas.Pop();
    Add(Hot::PlaceEdge, { settings.sidebar - 2, top, settings.sidebar + 6, bottom });
}

// ---------------------------------------------------------------- the files

Grid Window::Measure(const Tab& t)
{
    Grid g;
    const float left = settings.sidebar + 4, right = width - 8 - (settings.preview ? settings.pane + 4 : 0), top = Size::title + Size::nav + Size::tools;
    g.details = !t.path.empty() && !t.view.icons;
    g.area = { left, top + (g.details ? Size::header : 1), std::max(left + 60, right), std::max(top + 60, height - Size::status) };
    const float w = Width(g.area);
    const int count = (int)t.items.size();
    if (g.details) { g.width = w - 16; g.height = Size::row; g.left = 6; g.top = 4; }
    else
    {
        g.width = t.path.empty() ? 270.f : std::max(96.f, t.view.icons + 28.f);
        g.height = t.path.empty() ? 80.f : t.view.icons + 56.f;
        g.columns = std::max(1, (int)((w - 24) / g.width));
        if (t.path.empty()) g.width = std::min(g.width, w - 24);
        else if (count >= g.columns) g.width += (w - 24 - g.columns * g.width) / g.columns; // share the room that is left
        g.left = 8;
        g.top = 8;
    }
    g.all = g.top + ((count + g.columns - 1) / g.columns) * g.height + 12;
    return g;
}

Box Window::BoxOf(const Grid& g, const Tab& t, int i) const
{
    const float x = g.area.left + g.left + (i % g.columns) * g.width, y = g.area.top + g.top + (i / g.columns) * g.height - t.scroll;
    return { x, y, x + g.width, y + g.height };
}

Box Window::NameBox(const Grid& g, const Box& b) const
{
    if (!g.details) return { b.left + 4, b.bottom - 42, b.right - 4, b.bottom - 6 };
    return { b.left + 36, b.top + 2, Columns(g)[1], b.bottom - 2 };
}

std::vector<float> Window::Columns(const Grid& g) const
{
    const float left = g.area.left + g.left, right = left + g.width;
    float w[3] = { settings.columns[0], settings.columns[1], settings.columns[2] };
    for (int least : { 1, 0, 2 }) if (g.width - w[0] - w[1] - w[2] < 220) w[least] = 0; // the name matters most, then size, date and type
    return { left, right - w[2] - w[1] - w[0], right - w[2] - w[1], right - w[2], right };
}

static wstring ErrorText(DWORD error)
{
    switch (error)
    {
    case ERROR_ACCESS_DENIED: return L"You don't have permission to open this folder.";
    case ERROR_PATH_NOT_FOUND:
    case ERROR_FILE_NOT_FOUND:
    case ERROR_INVALID_NAME:
    case ERROR_DIRECTORY: return L"This folder is no longer here.";
    case ERROR_NOT_READY: return L"There is no disk in this drive.";
    case ERROR_BAD_NETPATH:
    case ERROR_BAD_NET_NAME: return L"The network folder can't be reached.";
    }
    wchar_t text[512] = {};
    FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, nullptr, error, 0, text, 512, nullptr);
    return text;
}

void Window::PaintFiles()
{
    const Tab& t = Now();
    const Grid g = Measure(t);
    const Box panel = { g.area.left, Size::title + Size::nav + Size::tools, g.area.right, g.area.bottom };
    canvas.Fill(panel, look.panel, Size::panelRadius);
    canvas.Stroke(panel, look.panelLine, Size::panelRadius);
    Add(Hot::List, panel);
    if (dropping && !dropOn.empty() && SamePath(dropOn, t.path)) canvas.Stroke(panel, look.accent, Size::panelRadius, 2);

    if (g.details)
    {
        const float y = panel.top, ends = panel.top + Size::header;
        const wchar_t* names[] = { L"Name", L"Date modified", L"Type", L"Size" };
        const std::vector<float> x = Columns(g);
        canvas.Push({ panel.left, y, panel.right, ends });
        for (int i = 0; i < 4; i++)
        {
            const Box b = { x[i], y + 3, x[i + 1], ends - 3 };
            if (Width(b) < 10) continue;
            if (hot.hot == Hot::Column && hot.index == i) canvas.Fill(b, look.hover, Size::radius);
            canvas.Text(names[i], { b.left + (i ? 8 : 36), b.top, b.right - (i == 3 ? 10 : 22), b.bottom }, Font::Small, look.dim, i == 3 ? Right : DWRITE_TEXT_ALIGNMENT_LEADING);
            if ((int)t.view.sort == i) canvas.Icon(t.view.down ? Glyph::ChevronDown : Glyph::ChevronUp, { (b.left + b.right) / 2 - 8, y + 1, (b.left + b.right) / 2 + 8, y + 9 }, 7, look.dim);
            Add(Hot::Column, b, i);
        }
        for (int i = 1; i < 4; i++)
        {
            if (x[i + 1] - x[i] < 10) continue;
            canvas.Line({ x[i], y + 9 }, { x[i], ends - 9 }, look.line);
            Add(Hot::ColumnEdge, { x[i] - 4, y, x[i] + 4, ends }, i - 1);
        }
        canvas.Pop();
        canvas.Line({ panel.left + 1, ends - .5f }, { panel.right - 1, ends - .5f }, look.line);
    }

    canvas.Push(Inset(g.area, 1, 1));
    const int count = (int)t.items.size();
    const int first = std::max(0, (int)((t.scroll - g.top) / g.height)) * g.columns, last = std::min(count, ((int)((t.scroll + Height(g.area) - g.top) / g.height) + 1) * g.columns);
    for (int i = first; i < last; i++)
    {
        const Box b = BoxOf(g, t, i);
        if (t.path.empty()) PaintDrive(i, b);
        else if (g.details) PaintRow(i, b);
        else PaintTile(i, b);
    }

    wstring message;
    if (t.error) message = ErrorText(t.error);
    else if (!count && t.loading) { if (GetTickCount64() - t.asked > 250) message = t.query.empty() ? L"Opening\x2026" : L"Searching\x2026"; }
    else if (!count && !t.path.empty()) message = t.query.empty() ? L"This folder is empty" : L"Nothing found";
    if (!message.empty()) canvas.Text(message, { g.area.left + 20, g.area.top + 40, g.area.right - 20, g.area.top + 70 }, Font::Body, look.dim, Center);

    if (hold == Hold::Marquee)
    {
        const float dy = g.area.top - t.scroll;
        const Box m = { g.area.left + std::min(marquee.left, marquee.right), dy + std::min(marquee.top, marquee.bottom), g.area.left + std::max(marquee.left, marquee.right), dy + std::max(marquee.top, marquee.bottom) };
        Color c = look.accent;
        c.a = .15f;
        canvas.Fill(m, c, 2);
        c.a = .8f;
        canvas.Stroke(m, c, 2);
    }
    canvas.Pop();

    if (g.all > Height(g.area) + 1)
    {
        const bool wide = hold == Hold::Scroll || hot.hot == Hot::Scroll;
        const float track = Height(g.area) - 8, size = std::max(32.f, track * Height(g.area) / g.all), at = g.area.top + 4 + (track - size) * t.scroll / std::max(1.f, g.all - Height(g.area));
        const float w = wide ? 6.f : 2.f;
        canvas.Fill({ g.area.right - 4 - w, at, g.area.right - 4, at + size }, look.faint, w / 2);
        Add(Hot::Scroll, { g.area.right - 14, g.area.top, g.area.right, g.area.bottom });
    }
}

static wstring Shown(const Item& i, bool extensions)
{
    if (i.Folder()) return i.name;
    if (Extension(i.name) == L".lnk" || Extension(i.name) == L".url") return Stem(i.name); // Windows never shows these two
    return extensions ? i.name : Stem(i.name);
}

void Window::PaintRow(int index, const Box& b)
{
    const Tab& t = Now();
    const Item& item = t.items[index];
    const wstring path = PathOf(t, item);
    const bool over = hot.hot == Hot::List && hot.index == index && hold != Hold::Marquee, drop = dropping && item.Folder() && SamePath(dropOn, path);
    const Box back = Inset(b, 0, 1);
    if (item.selected || drop) canvas.Fill(back, over ? look.selectedHover : look.selected, Size::radius);
    else if (over) canvas.Fill(back, look.hover, Size::radius);
    if (index == t.focus && !field && active && (GetKeyState(VK_CONTROL) < 0 || !item.selected)) canvas.Stroke(back, look.faint, Size::radius);

    const float faded = item.Hidden() || (!cut.empty() && cut.count(path)) ? .5f : 1;
    Color text = look.text, dim = look.dim;
    text.a *= faded;
    dim.a *= faded;
    const Grid g = Measure(t);
    const Box name = NameBox(g, b);
    DrawPicture(PictureOf(path, &item, 16, false), { b.left + 12, b.top + 8, b.left + 28, b.top + 24 }, faded);
    if (renaming == path) { renameBox = { name.left - 6, name.top, name.right, name.bottom }; }
    else
    {
        const wstring shown = Shown(item, settings.extensions);
        Box line = { name.left, name.top, name.right - 8, name.bottom };
        if (!t.query.empty() && !item.where.empty())
        {
            const float w = std::min(canvas.Measure(shown, Font::Body) + 14, Width(line) * .7f);
            canvas.Text(item.where, { line.left + w, line.top, line.right, line.bottom }, Font::Small, look.faint);
            line.right = line.left + w - 6;
        }
        canvas.Text(shown, line, Font::Body, text);
    }
    const std::vector<float> x = Columns(g);
    const wstring cells[] = { DateText(item.modified), item.type ? *item.type : L"", item.Folder() ? L"" : SizeText(item.size) };
    for (int i = 0; i < 3; i++)
    {
        canvas.Text(cells[i], { x[i + 1] + 8, b.top, x[i + 2] - 10, b.bottom }, Font::Small, dim, i == 2 ? Right : DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    if (renaming == path)
    {
        canvas.Fill(renameBox, look.card, Size::radius);
        canvas.Stroke(renameBox, look.accent, Size::radius);
        rename.Draw(canvas, look, Inset(renameBox, 6, 1), Font::Body, look.text, field == &rename && active);
        Add(Hot::RenameField, renameBox);
    }
}

void Window::PaintTile(int index, const Box& b)
{
    const Tab& t = Now();
    const Item& item = t.items[index];
    const wstring path = PathOf(t, item);
    const bool over = hot.hot == Hot::List && hot.index == index && hold != Hold::Marquee, drop = dropping && item.Folder() && SamePath(dropOn, path);
    const Box back = Inset(b, 2, 2);
    if (item.selected || drop) canvas.Fill(back, over ? look.selectedHover : look.selected, Size::radius + 2);
    else if (over) canvas.Fill(back, look.hover, Size::radius + 2);
    if (index == t.focus && !field && active && (GetKeyState(VK_CONTROL) < 0 || !item.selected)) canvas.Stroke(back, look.faint, Size::radius + 2);

    const float faded = item.Hidden() || (!cut.empty() && cut.count(path)) ? .5f : 1, size = (float)t.view.icons, x = (b.left + b.right - size) / 2;
    const Box picture = { x, b.top + 8, x + size, b.top + 8 + size };
    ID2D1Bitmap* bitmap = PictureOf(path, &item, size, true);
    if (!bitmap) bitmap = PictureOf(path, &item, size, false); // the plain icon until the thumbnail is there
    DrawPicture(bitmap, picture, faded);
    const Box name = { b.left + 8, b.top + size + 13, b.right - 8, b.bottom - 6 };
    if (renaming == path)
    {
        renameBox = { b.left + 4, name.top, b.right - 4, name.top + 26 };
        canvas.Fill(renameBox, look.card, Size::radius);
        canvas.Stroke(renameBox, look.accent, Size::radius);
        rename.Draw(canvas, look, Inset(renameBox, 6, 1), Font::Small, look.text, field == &rename && active);
        Add(Hot::RenameField, renameBox);
        return;
    }
    Color text = look.text;
    text.a *= faded;
    const wstring shown = Shown(item, settings.extensions);
    if (canvas.Measure(shown, Font::Small) <= Width(name)) { canvas.Text(shown, { name.left, name.top, name.right, name.top + 18 }, Font::Small, text, Center); return; }
    canvas.Text(shown, name, Font::Small, text, Center, true);
}

void Window::PaintDrive(int index, const Box& b)
{
    const Tab& t = Now();
    const Item& item = t.items[index];
    const Box back = Inset(b, 4, 4);
    const bool over = hot.hot == Hot::List && hot.index == index;
    canvas.Fill(back, item.selected ? look.selected : over ? look.hover : look.field, Size::panelRadius);
    canvas.Stroke(back, look.fieldLine, Size::panelRadius);
    DrawPicture(PictureOf(item.where, nullptr, 32, false), { back.left + 14, back.top + 18, back.left + 46, back.top + 50 });
    const float x = back.left + 60, right = back.right - 14;
    canvas.Text(item.name, { x, back.top + 8, right, back.top + 28 }, Font::Body, look.text);
    if (!item.total) return;
    const float used = 1 - (float)((double)item.free / (double)item.total);
    canvas.Fill({ x, back.top + 33, right, back.top + 37 }, look.line, 2);
    canvas.Fill({ x, back.top + 33, x + std::max(4.f, (right - x) * used), back.top + 37 }, used > .92f ? look.danger : look.accent, 2);
    canvas.Text(SizeText(item.free) + L" free of " + SizeText(item.total), { x, back.top + 42, right, back.top + 60 }, Font::Small, look.dim);
}

// ---------------------------------------------------------------- preview, status, quick look

void Window::PaintPane()
{
    const Tab& t = Now();
    const float left = width - 8 - settings.pane, top = Size::title + Size::nav + Size::tools;
    const Box panel = { left, top, width - 8, height - Size::status };
    canvas.Fill(panel, look.panel, Size::panelRadius);
    canvas.Stroke(panel, look.panelLine, Size::panelRadius);
    Add(Hot::PaneEdge, { left - 6, top, left + 3, panel.bottom });
    const Box in = Inset(panel, 16, 16);

    int count = 0, one = -1;
    unsigned long long size = 0;
    for (int i = 0; i < (int)t.items.size(); i++) if (t.items[i].selected) { count++; one = i; size += t.items[i].size; }
    canvas.Push(panel);
    if (count != 1 || t.path.empty())
    {
        const wstring text = count > 1 ? std::to_wstring(count) + L" selected" + (size ? L", " + SizeText(size) : L"") : L"Select a file to see it here";
        canvas.Text(text, { in.left, in.top + 20, in.right, in.top + 50 }, Font::Body, look.dim, Center);
        canvas.Pop();
        return;
    }
    const Item& item = t.items[one];
    const wstring path = PathOf(t, item);
    const float side = std::min(Width(in), std::max(80.f, Height(in) - 190));
    wstring dimensions;
    ID2D1Bitmap* bitmap = PictureOf(path, &item, 512, true, true, &dimensions);
    if (!bitmap) bitmap = PictureOf(path, &item, 96, false);
    DrawPicture(bitmap, { in.left, in.top, in.right, in.top + side });
    float y = in.top + side + 14;
    canvas.Text(Shown(item, settings.extensions), { in.left, y, in.right, y + 40 }, Font::Strong, look.text, DWRITE_TEXT_ALIGNMENT_LEADING, true);
    y += 46;
    const std::pair<const wchar_t*, wstring> facts[] = { { L"Type", item.type ? *item.type : L"" }, { L"Size", item.Folder() ? L"" : SizeText(item.size) }, { L"Dimensions", dimensions }, { L"Modified", DateText(item.modified) } };
    for (const auto& [name, value] : facts)
    {
        if (value.empty()) continue;
        canvas.Text(name, { in.left, y, in.left + 84, y + 24 }, Font::Small, look.dim);
        canvas.Text(value, { in.left + 88, y, in.right, y + 24 }, Font::Small, look.text);
        y += 24;
    }
    canvas.Pop();
}

void Window::PaintStatus()
{
    const Tab& t = Now();
    const float y = height - Size::status;
    int count = 0;
    bool folders = false;
    unsigned long long size = 0;
    for (const Item& i : t.items) if (i.selected) { count++; size += i.size; folders |= i.Folder(); }
    wstring text = std::to_wstring(t.items.size()) + (t.items.size() == 1 ? L" item" : L" items");
    if (count) text += L"     " + std::to_wstring(count) + L" selected" + (!folders && !t.path.empty() ? L", " + SizeText(size) : L"");
    if (t.loading && !t.query.empty()) text += L"     Searching\x2026";
    if (JobsRunning()) text += L"     Working\x2026";
    const bool note = !notice.empty() && GetTickCount64() - noticeAt < 6000;
    canvas.Text(note ? notice : text, { settings.sidebar + 14, y, width - 100, height }, Font::Small, !note ? look.dim : noticeGood ? look.text : look.warn);
    if (!update.empty())
    {
        const wstring words = L"Restart to update";
        const float w = canvas.Measure(words, Font::Small) + 20;
        const Box b = { width - 90 - w, y + 3, width - 90, height - 3 };
        canvas.Fill(b, look.accent, Size::radius);
        canvas.Text(words, b, Font::Small, look.onAccent, Center);
        Add(Hot::Restart, b, -1, L"A new version is ready. Your tabs come back.");
    }
    if (t.path.empty()) return;
    const Box list = { width - 72, y + 3, width - 44, height - 3 }, grid = { width - 40, y + 3, width - 12, height - 3 };
    Button(Hot::ViewList, Glyph::List, list, L"Details (Ctrl+Shift+6)", true, !t.view.icons);
    Button(Hot::ViewGrid, Glyph::Grid, grid, L"Large icons (Ctrl+Shift+2)", true, t.view.icons != 0);
}

void Window::PaintLook() // the space bar: the selected file, large
{
    const Tab& t = Now();
    if (t.focus < 0 || t.focus >= (int)t.items.size() || t.path.empty()) { looking = false; return; }
    const Item& item = t.items[t.focus];
    const wstring path = PathOf(t, item);
    zones.clear();
    Add(Hot::Look, { 0, 0, width, height });
    canvas.Fill({ 0, 0, width, height }, look.scrim);
    const Box card = { width * .08f, height * .06f, width * .92f, height * .94f };
    canvas.Fill(card, look.card, Size::panelRadius);
    canvas.Stroke(card, look.line, Size::panelRadius);
    wstring dimensions;
    const Box picture = { card.left + 20, card.top + 20, card.right - 20, card.bottom - 60 };
    const float size = std::clamp(std::max(Width(picture), Height(picture)), 256.f, 1600.f);
    ID2D1Bitmap* bitmap = PictureOf(path, &item, roundf(size / 256) * 256, true, true, &dimensions);
    if (!bitmap) bitmap = PictureOf(path, &item, 96, false);
    DrawPicture(bitmap, picture);
    wstring about = item.type ? *item.type : L"";
    if (!item.Folder()) about += L"     " + SizeText(item.size);
    if (!dimensions.empty()) about += L"     " + dimensions;
    canvas.Text(Shown(item, true), { card.left + 20, card.bottom - 52, card.right - 20, card.bottom - 30 }, Font::Strong, look.text, Center);
    canvas.Text(about, { card.left + 20, card.bottom - 30, card.right - 20, card.bottom - 10 }, Font::Small, look.dim, Center);
}
