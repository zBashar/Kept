#include "field.h"

void Field::Set(const wstring& value, bool selectAll)
{
    text = value;
    caret = (int)text.size();
    anchor = selectAll ? 0 : caret;
    scroll = 0;
}

void Field::Erase()
{
    const int from = std::min(caret, anchor), to = std::max(caret, anchor);
    text.erase(from, to - from);
    caret = anchor = from;
}

void Field::Insert(const wstring& value)
{
    touched = GetTickCount64();
    Erase();
    wstring clean;
    for (wchar_t c : value) if (c >= 32 && c != 127) clean += c; // one line only
    text.insert(caret, clean);
    caret = anchor = caret + (int)clean.size();
}

static bool Mark(wchar_t c) // sits on the letter before it, so the caret never stops between them
{
    return (c >= 0x0300 && c <= 0x036F) || (c >= 0x064B && c <= 0x065F) || c == 0x0670 || IS_LOW_SURROGATE(c);
}

int Field::Step(int at, int direction, bool word) const
{
    const int size = (int)text.size();
    auto space = [&](int i) { return !iswalnum(text[i]) && !Mark(text[i]); };
    do at += direction; while (at > 0 && at < size && Mark(text[at]));
    at = std::clamp(at, 0, size);
    if (!word) return at;
    if (direction < 0)
    {
        while (at > 0 && space(at)) at--;
        while (at > 0 && !space(at - 1)) at--;
    }
    else
    {
        while (at < size && !space(at)) at++;
        while (at < size && space(at)) at++;
    }
    return at;
}

bool Field::RightToLeft() const
{
    for (wchar_t c : text)
    {
        if ((c >= 0x0590 && c <= 0x08FF) || (c >= 0xFB1D && c <= 0xFEFC)) return true;
        if (iswalpha(c)) return false;
    }
    return false;
}

bool Field::Key(HWND window, WPARAM key)
{
    touched = GetTickCount64();
    const bool control = GetKeyState(VK_CONTROL) < 0, shift = GetKeyState(VK_SHIFT) < 0;
    auto go = [&](int to) { caret = to; if (!shift) anchor = caret; return true; };
    const int from = std::min(caret, anchor), to = std::max(caret, anchor);
    switch (key)
    {
    case VK_LEFT:
    case VK_RIGHT:
    {
        const int direction = (key == VK_RIGHT) != RightToLeft() ? 1 : -1;
        if (!shift && !control && from != to) return go(direction > 0 ? to : from);
        return go(Step(caret, direction, control));
    }
    case VK_HOME: return go(0);
    case VK_END: return go((int)text.size());
    case VK_BACK:
        if (from == to) anchor = Step(caret, -1, control);
        Erase();
        return true;
    case VK_DELETE:
        if (from == to) anchor = Step(caret, 1, control);
        Erase();
        return true;
    case 'A': if (control) { Select(0, (int)text.size()); return true; } break;
    case 'V': if (control) { Insert(TextFromClipboard(window)); return true; } break;
    case 'C':
    case 'X':
        if (!control || shift) break;
        if (from != to && PutText(window, text.substr(from, to - from)) && key == 'X') Erase();
        return true;
    }
    return false;
}

bool Field::Char(wchar_t c)
{
    if (c < 32 || c == 127) return false;
    Insert(wstring(1, c));
    return true;
}

int Field::Hit(Canvas& canvas, Dot at)
{
    ComPtr<IDWriteTextLayout> layout = canvas.Layout(text, used, 100000, Height(shown));
    if (!layout) return 0;
    BOOL after = FALSE, inside = FALSE;
    DWRITE_HIT_TEST_METRICS m = {};
    layout->HitTestPoint(at.x - shown.left + scroll, Height(shown) / 2, &after, &inside, &m);
    return std::clamp((int)(m.textPosition + (after ? m.length : 0)), 0, (int)text.size());
}

void Field::Press(Canvas& canvas, Dot at, bool extend) { touched = GetTickCount64(); caret = Hit(canvas, at); if (!extend) anchor = caret; }
void Field::Drag(Canvas& canvas, Dot at) { caret = Hit(canvas, at); }

void Field::SelectWord()
{
    int from = caret, to = caret;
    while (from > 0 && iswalnum(text[from - 1])) from--;
    while (to < (int)text.size() && iswalnum(text[to])) to++;
    Select(from, to);
}

void Field::Draw(Canvas& canvas, const Look& look, const Box& box, Font font, const Color& color, bool focused, const wstring& hint)
{
    used = font;
    shown = box;
    canvas.Push(box);
    if (text.empty() && !hint.empty()) canvas.Text(hint, box, font, look.dim);
    // Laid out from the left also in Arabic, so the letters stay where they are while typing.
    if (ComPtr<IDWriteTextLayout> layout = canvas.Layout(text, font, 100000, Height(box)))
    {
        DWRITE_HIT_TEST_METRICS m = {};
        float x = 0, y = 0;
        layout->HitTestTextPosition(caret, FALSE, &x, &y, &m);
        if (!focused) scroll = 0;
        else if (x - scroll > Width(box) - 2) scroll = x - Width(box) + 2;
        else if (x < scroll) scroll = std::max(0.f, x - 20);
        const float middle = (box.top + box.bottom) / 2, half = 9;
        if (focused && caret != anchor)
        {
            DWRITE_HIT_TEST_METRICS parts[16];
            UINT32 count = 0;
            const int from = std::min(caret, anchor), to = std::max(caret, anchor);
            Color mark = look.accent;
            mark.a = .4f;
            if (SUCCEEDED(layout->HitTestTextRange(from, to - from, 0, 0, parts, 16, &count)))
                for (UINT32 i = 0; i < count; i++) canvas.Fill({ box.left - scroll + parts[i].left, middle - half, box.left - scroll + parts[i].left + parts[i].width, middle + half }, mark);
        }
        canvas.Layout(layout.Get(), { box.left - scroll, box.top }, color);
        const UINT blink = GetCaretBlinkTime();
        if (focused && (blink == INFINITE || !blink || (GetTickCount64() - touched) / blink % 2 == 0)) canvas.Fill({ box.left - scroll + x, middle - half, box.left - scroll + x + 1.2f, middle + half }, look.text);
    }
    canvas.Pop();
}
