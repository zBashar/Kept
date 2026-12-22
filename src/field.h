// One line of text that can be edited: the address bar, the search box and renaming. Handles English and Arabic.
#pragma once
#include "look.h"

class Field
{
public:
    wstring text;
    int caret = 0, anchor = 0;

    void Set(const wstring& value, bool selectAll);
    void Select(int from, int to) { anchor = from; caret = to; }
    void Insert(const wstring& value);
    bool Key(HWND window, WPARAM key); // true: it was for this field
    bool Char(wchar_t c);
    void Press(Canvas& canvas, Dot at, bool extend); // the mouse went down
    void Drag(Canvas& canvas, Dot at);
    void SelectWord();
    void Draw(Canvas& canvas, const Look& look, const Box& box, Font font, const Color& color, bool focused, const wstring& hint = L"");
    Box Where() const { return shown; } // of the text, as last drawn

private:
    int Hit(Canvas& canvas, Dot at);
    int Step(int from, int direction, bool word) const;
    bool RightToLeft() const;
    void Erase();
    Font used = Font::Body;
    float scroll = 0;
    ULONGLONG touched = 0; // the caret starts blinking from here
    Box shown = {};
};
