#include "look.h"
#include <d3d11.h>
#include <dcomp.h>
#include <dxgi1_3.h>

// ---------------------------------------------------------------- the theme of Windows

static DWORD Registry(const wchar_t* key, const wchar_t* name, DWORD otherwise)
{
    DWORD value = 0, size = sizeof value;
    return RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, nullptr, &value, &size) ? otherwise : value;
}

static Color System(int index) { const COLORREF c = GetSysColor(index); return { GetRValue(c) / 255.f, GetGValue(c) / 255.f, GetBValue(c) / 255.f, 1 }; }

void Look::Read()
{
    static const wchar_t* themes = L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    dark = !Registry(themes, L"AppsUseLightTheme", 1);
    const bool transparent = Registry(themes, L"EnableTransparency", 1);
    HIGHCONTRASTW high = { sizeof high };
    contrast = SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof high, &high, 0) && (high.dwFlags & HCF_HIGHCONTRASTON);
    glass = transparent && !contrast;

    // Windows keeps the accent colour in eight shades. Its own apps use a lighter one on dark and a darker one on light.
    accent = dark ? Rgb(0x60CDFF) : Rgb(0x005FB8);
    BYTE shades[32];
    DWORD size = sizeof shades;
    if (!RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent", L"AccentPalette", RRF_RT_REG_BINARY, nullptr, shades, &size) && size == 32)
    {
        const BYTE* c = shades + 4 * (dark ? 1 : 4);
        accent = Rgb(c[0] << 16 | c[1] << 8 | c[2]);
    }
    const float bright = accent.r * .299f + accent.g * .587f + accent.b * .114f;
    onAccent = bright > .55f ? Rgb(0) : Rgb(0xFFFFFF);
    if (dark)
    {
        base = Rgb(0x202020); bar = Rgb(0xFFFFFF, .055f); panel = glass ? Rgb(0x3A3A3A, .3f) : Rgb(0x272727); panelLine = Rgb(0x000000, .1f);
        text = Rgb(0xFFFFFF); dim = Rgb(0xFFFFFF, .786f); faint = Rgb(0xFFFFFF, .5f);
        hover = Rgb(0xFFFFFF, .06f); press = Rgb(0xFFFFFF, .035f); line = Rgb(0xFFFFFF, .084f);
        field = Rgb(0xFFFFFF, .06f); fieldLine = Rgb(0xFFFFFF, .09f); scrim = Rgb(0x000000, .55f); card = Rgb(0x2C2C2C); danger = Rgb(0xFF99A4); warn = Rgb(0xFCE100);
    }
    else
    {
        base = Rgb(0xF3F3F3); bar = Rgb(0xFFFFFF, .7f); panel = glass ? Rgb(0xFFFFFF, .5f) : Rgb(0xFBFBFB); panelLine = Rgb(0x000000, .058f);
        text = Rgb(0x000000, .894f); dim = Rgb(0x000000, .606f); faint = Rgb(0x000000, .446f);
        hover = Rgb(0x000000, .04f); press = Rgb(0x000000, .025f); line = Rgb(0x000000, .08f);
        field = Rgb(0xFFFFFF, .7f); fieldLine = Rgb(0x000000, .08f); scrim = Rgb(0x000000, .35f); card = Rgb(0xFFFFFF); danger = Rgb(0xC42B1C); warn = Rgb(0x9D5D00);
    }
    selected = accent; selected.a = dark ? .2f : .14f;
    selectedHover = accent; selectedHover.a = dark ? .28f : .2f;
    if (contrast)
    {
        base = bar = panel = field = card = System(COLOR_WINDOW);
        text = dim = panelLine = fieldLine = line = danger = warn = System(COLOR_WINDOWTEXT);
        faint = System(COLOR_GRAYTEXT);
        accent = System(COLOR_HIGHLIGHT);
        onAccent = System(COLOR_HIGHLIGHTTEXT);
        hover = selected = selectedHover = press = accent; hover.a = .25f; press.a = .4f; selected.a = .45f; selectedHover.a = .6f;
    }
}

// ---------------------------------------------------------------- drawing

template <class T> static void Import(const wchar_t* dll, const char* name, T& function) { function = (T)(void*)GetProcAddress(LoadLibraryExW(dll, nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32), name); }

bool Canvas::Create(HWND w)
{
    window = w;
    D2D1_FACTORY_OPTIONS options = {};
    if (FAILED(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), &options, (void**)factory.ReleaseAndGetAddressOf()))) return false;
    if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory), (IUnknown**)write.ReleaseAndGetAddressOf()))) return false;

    ComPtr<IDWriteFontCollection> installed;
    write->GetSystemFontCollection(&installed);
    auto pick = [&](std::initializer_list<const wchar_t*> names)
    {
        for (const wchar_t* n : names)
        {
            UINT32 index;
            BOOL there = FALSE;
            if (installed && SUCCEEDED(installed->FindFamilyName(n, &index, &there)) && there) return wstring(n);
        }
        return wstring(L"Segoe UI");
    };
    const wstring body = pick({ L"Segoe UI Variable Text", L"Segoe UI" }), small = pick({ L"Segoe UI Variable Small", L"Segoe UI" }), title = pick({ L"Segoe UI Variable Display", L"Segoe UI" });
    iconFont = pick({ L"Segoe Fluent Icons", L"Segoe MDL2 Assets" });
    auto make = [&](const wstring& family, float size, DWRITE_FONT_WEIGHT weight, ComPtr<IDWriteTextFormat>& format)
    {
        write->CreateTextFormat(family.c_str(), nullptr, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, L"", format.ReleaseAndGetAddressOf());
        if (format) format->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    };
    make(body, 13.5f, DWRITE_FONT_WEIGHT_NORMAL, fonts[(int)Font::Body]);
    make(body, 13.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD, fonts[(int)Font::Strong]);
    make(small, 12, DWRITE_FONT_WEIGHT_NORMAL, fonts[(int)Font::Small]);
    make(title, 20, DWRITE_FONT_WEIGHT_SEMI_BOLD, fonts[(int)Font::Title]);
    for (int i = 0; i < (int)Font::Count; i++)
    {
        if (!fonts[i]) return false;
        fonts[i]->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        write->CreateEllipsisTrimmingSign(fonts[i].Get(), &dots[i]);
        const DWRITE_TRIMMING trim = { DWRITE_TRIMMING_GRANULARITY_CHARACTER, 0, 0 };
        fonts[i]->SetTrimming(&trim, dots[i].Get());
    }
    dpi = (float)GetDpiForWindow(window);
    composed = Compose() && Backbuffer();
    if (!composed) Drop();
    return true;
}

// A picture that can be see-through, so that Mica shows behind it.
bool Canvas::Compose()
{
    HRESULT(WINAPI * create3d)(IDXGIAdapter*, D3D_DRIVER_TYPE, HMODULE, UINT, const D3D_FEATURE_LEVEL*, UINT, UINT, ID3D11Device**, D3D_FEATURE_LEVEL*, ID3D11DeviceContext**);
    HRESULT(WINAPI * createComposition)(IDXGIDevice*, REFIID, void**);
    Import(L"d3d11.dll", "D3D11CreateDevice", create3d);
    Import(L"dcomp.dll", "DCompositionCreateDevice", createComposition);
    if (!create3d || !createComposition) return false;
    ComPtr<ID3D11Device> d3d;
    if (FAILED(create3d(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION, &d3d, nullptr, nullptr))
        && FAILED(create3d(nullptr, D3D_DRIVER_TYPE_WARP, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION, &d3d, nullptr, nullptr))) return false;
    ComPtr<IDXGIDevice1> dxgi;
    ComPtr<IDXGIAdapter> adapter;
    ComPtr<IDXGIFactory2> makes;
    ComPtr<ID2D1Device> device;
    ComPtr<IDXGISwapChain1> chain;
    if (FAILED(d3d.As(&dxgi)) || FAILED(dxgi->GetAdapter(&adapter)) || FAILED(adapter->GetParent(IID_PPV_ARGS(&makes)))) return false;
    dxgi->SetMaximumFrameLatency(1);
    if (FAILED(factory->CreateDevice(dxgi.Get(), &device)) || FAILED(device->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &context))) return false;
    RECT r;
    GetClientRect(window, &r);
    DXGI_SWAP_CHAIN_DESC1 about = {};
    about.Width = std::max(1L, r.right);
    about.Height = std::max(1L, r.bottom);
    about.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    about.SampleDesc.Count = 1;
    about.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    about.BufferCount = 2;
    about.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
    about.AlphaMode = DXGI_ALPHA_MODE_PREMULTIPLIED;
    if (FAILED(makes->CreateSwapChainForComposition(d3d.Get(), &about, nullptr, &chain))) return false;
    ComPtr<IDCompositionDevice> comp;
    ComPtr<IDCompositionTarget> on;
    ComPtr<IDCompositionVisual> picture;
    if (FAILED(createComposition(dxgi.Get(), IID_PPV_ARGS(&comp))) || FAILED(comp->CreateTargetForHwnd(window, TRUE, &on)) || FAILED(comp->CreateVisual(&picture))
        || FAILED(picture->SetContent(chain.Get())) || FAILED(on->SetRoot(picture.Get())) || FAILED(comp->Commit())) return false;
    swap = chain;
    device3d = d3d;
    composition = comp;
    compositionTarget = on;
    visual = picture;
    context.As(&target);
    return true;
}

bool Canvas::Backbuffer()
{
    ComPtr<IDXGISwapChain1> chain;
    ComPtr<IDXGISurface> surface;
    ComPtr<ID2D1Bitmap1> bitmap;
    if (!swap || FAILED(swap.As(&chain)) || FAILED(chain->GetBuffer(0, IID_PPV_ARGS(&surface)))) return false;
    D2D1_BITMAP_PROPERTIES1 about = {};
    about.pixelFormat = { DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED };
    about.dpiX = about.dpiY = dpi;
    about.bitmapOptions = D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
    if (FAILED(context->CreateBitmapFromDxgiSurface(surface.Get(), &about, &bitmap))) return false;
    context->SetTarget(bitmap.Get());
    context->SetDpi(dpi, dpi);
    context->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); // coloured edges need a solid background
    return true;
}

void Canvas::Drop()
{
    brush.Reset();
    target.Reset();
    plain.Reset();
    context.Reset();
    visual.Reset();
    compositionTarget.Reset();
    composition.Reset();
    swap.Reset();
    device3d.Reset();
    if (lost) lost();
}

void Canvas::Resize()
{
    dpi = (float)GetDpiForWindow(window);
    RECT r;
    GetClientRect(window, &r);
    const UINT w = std::max(1L, r.right), h = std::max(1L, r.bottom);
    if (composed && context)
    {
        ComPtr<IDXGISwapChain1> chain;
        swap.As(&chain);
        context->SetTarget(nullptr);
        if (FAILED(chain->ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, 0)) || !Backbuffer()) Drop();
    }
    else if (plain)
    {
        plain->Resize(D2D1_SIZE_U{ w, h });
        plain->SetDpi(dpi, dpi);
    }
}

bool Canvas::Begin(const Color& back)
{
    if (!target)
    {
        if (composed && !(Compose() && Backbuffer())) { Drop(); return false; }
        if (!composed)
        {
            RECT r;
            GetClientRect(window, &r);
            D2D1_RENDER_TARGET_PROPERTIES about = {};
            about.dpiX = about.dpiY = dpi;
            D2D1_HWND_RENDER_TARGET_PROPERTIES on = { window, { (UINT32)std::max(1L, r.right), (UINT32)std::max(1L, r.bottom) }, D2D1_PRESENT_OPTIONS_NONE };
            if (FAILED(factory->CreateHwndRenderTarget(&about, &on, &plain))) return false;
            plain.As(&target);
        }
    }
    target->BeginDraw();
    target->SetTransform(D2D1::Matrix3x2F::Identity());
    target->Clear(back);
    return true;
}

void Canvas::End()
{
    HRESULT hr = target->EndDraw();
    if (SUCCEEDED(hr) && composed)
    {
        ComPtr<IDXGISwapChain1> chain;
        swap.As(&chain);
        hr = chain->Present(1, 0);
    }
    if (FAILED(hr)) { Drop(); InvalidateRect(window, nullptr, FALSE); }
}

ID2D1SolidColorBrush* Canvas::Brush(const Color& color)
{
    if (!brush) target->CreateSolidColorBrush(color, &brush);
    else brush->SetColor(color);
    return brush.Get();
}

void Canvas::Fill(const Box& box, const Color& color, float radius)
{
    if (radius > 0) target->FillRoundedRectangle(D2D1_ROUNDED_RECT{ box, radius, radius }, Brush(color));
    else target->FillRectangle(box, Brush(color));
}

void Canvas::Stroke(const Box& box, const Color& color, float radius, float width)
{
    const Box inner = Inset(box, width / 2, width / 2);
    if (radius > 0) target->DrawRoundedRectangle(D2D1_ROUNDED_RECT{ inner, radius, radius }, Brush(color), width);
    else target->DrawRectangle(inner, Brush(color), width);
}

void Canvas::Line(Dot a, Dot b, const Color& color, float width) { target->DrawLine(a, b, Brush(color), width); }

ComPtr<IDWriteTextLayout> Canvas::Layout(const wstring& text, Font font, float width, float height)
{
    ComPtr<IDWriteTextLayout> layout;
    write->CreateTextLayout(text.c_str(), (UINT32)text.size(), fonts[(int)font].Get(), std::max(0.f, width), std::max(0.f, height), &layout);
    return layout;
}

void Canvas::Layout(IDWriteTextLayout* layout, Dot at, const Color& color) { target->DrawTextLayout(at, layout, Brush(color), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT); }

void Canvas::Text(const wstring& text, const Box& box, Font font, const Color& color, DWRITE_TEXT_ALIGNMENT align, bool wrap)
{
    if (text.empty() || Width(box) <= 0) return;
    ComPtr<IDWriteTextLayout> layout = Layout(text, font, Width(box), Height(box));
    if (!layout) return;
    layout->SetTextAlignment(align);
    if (wrap) { layout->SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP); layout->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR); }
    target->DrawTextLayout({ box.left, box.top }, layout.Get(), Brush(color), (D2D1_DRAW_TEXT_OPTIONS)(D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP));
}

void Canvas::Icon(wchar_t glyph, const Box& box, float size, const Color& color)
{
    auto& format = iconSizes[(int)(size * 4)];
    if (!format)
    {
        write->CreateTextFormat(iconFont.c_str(), nullptr, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, L"", &format);
        if (!format) return;
        format->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        format->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        format->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    }
    target->DrawText(&glyph, 1, format.Get(), box, Brush(color));
}

void Canvas::Image(ID2D1Bitmap* bitmap, const Box& box, float opacity)
{
    if (bitmap) target->DrawBitmap(bitmap, box, opacity, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
}

void Canvas::Push(const Box& clip) { target->PushAxisAlignedClip(clip, D2D1_ANTIALIAS_MODE_ALIASED); }
void Canvas::Pop() { target->PopAxisAlignedClip(); }

float Canvas::Measure(const wstring& text, Font font)
{
    DWRITE_TEXT_METRICS m = {};
    if (ComPtr<IDWriteTextLayout> layout = Layout(text, font, 10000, 100)) layout->GetMetrics(&m);
    return m.widthIncludingTrailingWhitespace;
}

ComPtr<ID2D1Bitmap> Canvas::Bitmap(const Picture& picture)
{
    ComPtr<ID2D1Bitmap> bitmap;
    if (!target || picture.pixels.empty()) return bitmap;
    const D2D1_BITMAP_PROPERTIES about = { { DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED }, 96, 96 };
    target->CreateBitmap(D2D1_SIZE_U{ (UINT32)picture.width, (UINT32)picture.height }, picture.pixels.data(), picture.width * 4, &about, &bitmap);
    return bitmap;
}
