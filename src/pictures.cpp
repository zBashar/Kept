// Icons and thumbnails. Windows makes them, a few threads fetch them, so a slow file never holds up the window.
#include "app.h"
#include <condition_variable>
#include <deque>
#include <mutex>

#include <thread>

static const PROPERTYKEY dimensionsKey = { { 0x6444048F, 0x4C8B, 0x11D1, { 0x8B, 0x70, 0x08, 0x00, 0x36, 0xB1, 0x1A, 0x03 } }, 13 }; // System.Image.Dimensions
static HWND target;
static std::mutex lock;
static std::condition_variable wake;
static std::deque<Wanted> queue;
static std::set<wstring> busy;

static bool Pixels(HBITMAP bitmap, Picture& picture)
{
    BITMAP info = {};
    if (!GetObjectW(bitmap, sizeof info, &info) || info.bmWidth <= 0 || !info.bmHeight) return false;
    const int w = info.bmWidth, h = abs(info.bmHeight);
    BITMAPINFO want = {};
    want.bmiHeader = { sizeof want.bmiHeader, w, -h, 1, 32, BI_RGB };
    picture.pixels.resize((size_t)w * h * 4);
    HDC dc = GetDC(nullptr);
    const bool ok = GetDIBits(dc, bitmap, 0, h, picture.pixels.data(), &want, DIB_RGB_COLORS) == h;
    ReleaseDC(nullptr, dc);
    if (!ok) { picture.pixels.clear(); return false; }
    picture.width = w;
    picture.height = h;
    bool any = false;
    for (size_t i = 3; i < picture.pixels.size() && !any; i += 4) any = picture.pixels[i] != 0;
    if (!any || info.bmBitsPixel != 32) for (size_t i = 3; i < picture.pixels.size(); i += 4) picture.pixels[i] = 255; // no transparency at all means it was left out
    for (size_t i = 0; i < picture.pixels.size(); i += 4) // some thumbnails come without premultiplied edges
        for (int c = 0; c < 3; c++) picture.pixels[i + c] = std::min(picture.pixels[i + c], picture.pixels[i + 3]);
    return true;
}

static void FromIcon(HICON icon, int size, Picture& picture)
{
    BITMAPINFO want = {};
    want.bmiHeader = { sizeof want.bmiHeader, size, -size, 1, 32, BI_RGB };
    void* bits = nullptr;
    HDC dc = CreateCompatibleDC(nullptr);
    HBITMAP bitmap = CreateDIBSection(dc, &want, DIB_RGB_COLORS, &bits, nullptr, 0);
    if (bitmap)
    {
        HGDIOBJ old = SelectObject(dc, bitmap);
        DrawIconEx(dc, 0, 0, icon, size, size, 0, nullptr, DI_NORMAL);
        GdiFlush();
        SelectObject(dc, old);
        Pixels(bitmap, picture);
        DeleteObject(bitmap);
    }
    DeleteDC(dc);
}

static void Fetch(const Wanted& want, Picture& picture)
{
    ComPtr<IShellItem> item;
    if (want.byType)
    {
        // Any file of this kind looks the same, so describe one instead of opening one.
        WIN32_FIND_DATAW about = {};
        about.dwFileAttributes = want.folder ? FILE_ATTRIBUTE_DIRECTORY : FILE_ATTRIBUTE_NORMAL;
        ComPtr<IBindCtx> context;
        struct About : IFileSystemBindData
        {
            WIN32_FIND_DATAW data; LONG count = 1;
            HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** out) override { if (id != IID_IUnknown && id != IID_IFileSystemBindData) { *out = nullptr; return E_NOINTERFACE; } *out = this; AddRef(); return S_OK; }
            ULONG STDMETHODCALLTYPE AddRef() override { return InterlockedIncrement(&count); }
            ULONG STDMETHODCALLTYPE Release() override { const LONG n = InterlockedDecrement(&count); if (!n) delete this; return n; }
            HRESULT STDMETHODCALLTYPE SetFindData(const WIN32_FIND_DATAW* d) override { data = *d; return S_OK; }
            HRESULT STDMETHODCALLTYPE GetFindData(WIN32_FIND_DATAW* d) override { *d = data; return S_OK; }
            virtual ~About() = default;
        };
        ComPtr<IFileSystemBindData> bind;
        bind.Attach(new About);
        bind->SetFindData(&about);
        if (SUCCEEDED(CreateBindCtx(0, &context)))
        {
            wchar_t name[] = L"File System Bind Data"; // STR_FILE_SYS_BIND_DATA
            context->RegisterObjectParam(name, bind.Get());
            SHCreateItemFromParsingName(want.path.c_str(), context.Get(), IID_PPV_ARGS(&item));
        }
    }
    else SHCreateItemFromParsingName(want.path.c_str(), nullptr, IID_PPV_ARGS(&item));

    ComPtr<IShellItemImageFactory> factory;
    if (item && SUCCEEDED(item.As(&factory)))
    {
        const SIZE size = { want.size, want.size };
        HBITMAP bitmap = nullptr;
        HRESULT hr = E_FAIL;
        if (want.thumbnail && want.inCloud) hr = factory->GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY, &bitmap); // never start a download for a picture
        else if (want.thumbnail)
        {
            hr = factory->GetImage(size, SIIGBF_THUMBNAILONLY, &bitmap);
            if (FAILED(hr)) hr = factory->GetImage(size, SIIGBF_RESIZETOFIT, &bitmap);
        }
        if (FAILED(hr)) hr = factory->GetImage(size, SIIGBF_ICONONLY, &bitmap);
        if (SUCCEEDED(hr) && bitmap) { Pixels(bitmap, picture); DeleteObject(bitmap); }
        if (want.dimensions && !want.inCloud)
        {
            ComPtr<IShellItem2> more;
            LPWSTR text = nullptr;
            if (SUCCEEDED(item.As(&more)) && SUCCEEDED(more->GetString(dimensionsKey, &text)))
            {
                for (const wchar_t* c = text; *c; c++) if (*c < 0x200E || *c > 0x202E) picture.dimensions += *c; // Windows wraps it in invisible direction marks
                CoTaskMemFree(text);
            }
        }
    }
    if (!picture.pixels.empty()) return;
    SHFILEINFOW info = {};
    const DWORD kind = want.folder ? FILE_ATTRIBUTE_DIRECTORY : FILE_ATTRIBUTE_NORMAL;
    if (SHGetFileInfoW(want.path.c_str(), kind, &info, sizeof info, SHGFI_ICON | (want.byType ? SHGFI_USEFILEATTRIBUTES : 0) | (want.size <= 20 ? SHGFI_SMALLICON : SHGFI_LARGEICON)) && info.hIcon)
    {
        FromIcon(info.hIcon, want.size <= 20 ? GetSystemMetrics(SM_CXSMICON) : GetSystemMetrics(SM_CXICON), picture);
        DestroyIcon(info.hIcon);
    }
}

void StartPictures(HWND window)
{
    target = window;
    for (int i = 0; i < 3; i++) std::thread([]
    {
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        for (;;)
        {
            Wanted want;
            {
                std::unique_lock hold(lock);
                wake.wait(hold, [] { return !queue.empty(); });
                want = std::move(queue.front());
                queue.pop_front();
                if (!busy.insert(want.key).second) continue;
            }
            auto* picture = new Picture;
            picture->key = want.key;
            Fetch(want, *picture);
            Send(target, WM_PICTURE, 0, picture);
            std::lock_guard hold(lock);
            busy.erase(want.key);
        }
    }).detach();
}

void WantPictures(std::vector<Wanted> list)
{
    {
        std::lock_guard hold(lock);
        queue.clear();
        for (Wanted& w : list) if (!busy.count(w.key)) queue.push_back(std::move(w));
    }
    wake.notify_all();
}
