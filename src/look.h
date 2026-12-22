// The look: colours, fonts, sizes and icons, all taken from the person's Windows theme. Nothing else in the app names a colour.
#pragma once
#include "app.h"
#include <d2d1_1.h>
#include <dwrite.h>

using Color = D2D1_COLOR_F;
using Box = D2D1_RECT_F;
using Dot = D2D1_POINT_2F;

inline Color Rgb(unsigned rgb, float alpha = 1) { return { (rgb >> 16 & 255) / 255.f, (rgb >> 8 & 255) / 255.f, (rgb & 255) / 255.f, alpha }; }
inline float Width(const Box& b) { return b.right - b.left; }
inline float Height(const Box& b) { return b.bottom - b.top; }
inline bool Contains(const Box& b, Dot p) { return p.x >= b.left && p.x < b.right && p.y >= b.top && p.y < b.bottom; }
inline Box Inset(const Box& b, float x, float y) { return { b.left + x, b.top + y, b.right - x, b.bottom - y }; }

struct Look
{
    bool dark = false, contrast = false, glass = false; // glass: Windows draws its Mica material behind the window
    Color base, bar, panel, panelLine, text, dim, faint, hover, press, selected, selectedHover, accent, onAccent, field, fieldLine, line, scrim, card, danger, warn;
    void Read(); // from Windows
};

namespace Size // in units that Windows scales with the screen
{
    constexpr float title = 42, tab = 240, tabLeast = 96, caption = 46, nav = 48, tools = 44, status = 28, row = 32, header = 32, place = 32, button = 32, radius = 4, panelRadius = 8;
}

enum class Font { Body, Strong, Small, Title, Count };

// Codes in "Segoe Fluent Icons" (Windows 11), the same in "Segoe MDL2 Assets" (Windows 10).
namespace Glyph
{
    constexpr wchar_t Back = 0xE72B, Forward = 0xE72A, Up = 0xE74A, Refresh = 0xE72C, Search = 0xE721, Close = 0xE711, Add = 0xE710, New = 0xE710, Cut = 0xE8C6, Copy = 0xE8C8, Paste = 0xE77F,
        Rename = 0xE8AC, Delete = 0xE74D, Sort = 0xE8CB, View = 0xF0E2, More = 0xE712, Pane = 0xE8A0, ChevronRight = 0xE76C, ChevronDown = 0xE70D, ChevronUp = 0xE70E, Undo = 0xE7A7,
        Minimize = 0xE921, Maximize = 0xE922, Restore = 0xE923, CloseWindow = 0xE8BB, Computer = 0xE7F4, List = 0xEA37, Grid = 0xF0E2, Pin = 0xE718, Check = 0xE73E;
}

class Canvas
{
public:
    bool Create(HWND window);
    void Resize();
    float Scale() const { return dpi / 96.f; }
    bool Begin(const Color& back);
    void End();

    void Fill(const Box& box, const Color& color, float radius = 0);
    void Stroke(const Box& box, const Color& color, float radius = 0, float width = 1);
    void Line(Dot a, Dot b, const Color& color, float width = 1);
    void Text(const wstring& text, const Box& box, Font font, const Color& color, DWRITE_TEXT_ALIGNMENT align = DWRITE_TEXT_ALIGNMENT_LEADING, bool wrap = false);
    void Icon(wchar_t glyph, const Box& box, float size, const Color& color); // in the middle of the box
    void Image(ID2D1Bitmap* bitmap, const Box& box, float opacity = 1);
    void Push(const Box& clip);
    void Pop();
    float Measure(const wstring& text, Font font);
    ComPtr<IDWriteTextLayout> Layout(const wstring& text, Font font, float width, float height);
    void Layout(IDWriteTextLayout* layout, Dot at, const Color& color);
    ComPtr<ID2D1Bitmap> Bitmap(const Picture& picture);
    bool Glass() const { return composed; }
    std::function<void()> lost; // the screen driver restarted: throw away every bitmap

private:
    void Drop();
    ID2D1SolidColorBrush* Brush(const Color& color);
    HWND window = nullptr;
    float dpi = 96;
    bool composed = false;
    ComPtr<ID2D1Factory1> factory;
    ComPtr<IDWriteFactory> write;
    ComPtr<IDWriteTextFormat> fonts[(int)Font::Count], wrapped, icons;
    std::map<int, ComPtr<IDWriteTextFormat>> iconSizes;
    wstring iconFont;
    ComPtr<IDWriteInlineObject> dots[(int)Font::Count];
    ComPtr<ID2D1RenderTarget> target;
    ComPtr<ID2D1HwndRenderTarget> plain;
    ComPtr<ID2D1DeviceContext> context;
    ComPtr<ID2D1SolidColorBrush> brush;
    ComPtr<IUnknown> swap, device3d, composition, compositionTarget, visual;
    bool Compose();
    bool Backbuffer();
};
