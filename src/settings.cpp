// Settings: one small text file. Unknown lines are ignored, so an older version can read a newer file.
#include "app.h"

wstring KnownFolder(REFKNOWNFOLDERID id)
{
    LPWSTR text = nullptr;
    wstring path;
    if (SUCCEEDED(SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, nullptr, &text))) path = text;
    CoTaskMemFree(text);
    return path;
}

wstring SettingsFile()
{
    const wstring folder = Join(KnownFolder(FOLDERID_LocalAppData), APP_NAME_W);
    CreateDirectoryW(folder.c_str(), nullptr);
    return Join(folder, L"settings.txt");
}

static wstring ReadText(const wstring& path)
{
    HANDLE file = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (file == INVALID_HANDLE_VALUE) return L"";
    std::string bytes(std::min<DWORD>(GetFileSize(file, nullptr), 4 << 20), 0);
    DWORD got = 0;
    if (!ReadFile(file, bytes.data(), (DWORD)bytes.size(), &got, nullptr)) got = 0;
    CloseHandle(file);
    wstring text(MultiByteToWideChar(CP_UTF8, 0, bytes.data(), got, nullptr, 0), 0);
    MultiByteToWideChar(CP_UTF8, 0, bytes.data(), got, text.data(), (int)text.size());
    return text;
}

static bool WindowsSays(const wchar_t* name, DWORD value) // what the person chose in Windows' own explorer
{
    DWORD v = 0, size = sizeof v;
    return !RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced", name, RRF_RT_REG_DWORD, nullptr, &v, &size) && v == value;
}

static wstring ViewText(const FolderView& v) { return std::to_wstring(v.icons) + L"\t" + std::to_wstring((int)v.sort) + L"\t" + std::to_wstring((int)v.down); }

static FolderView ReadView(const wchar_t* text)
{
    int icons = 0, sort = 0, down = 0;
    swscanf(text, L"%d\t%d\t%d", &icons, &sort, &down);
    return { icons ? std::clamp(icons, 48, 256) : 0, (Sort)std::clamp(sort, 0, 3), down != 0 };
}

void Settings::Load()
{
    hidden = WindowsSays(L"Hidden", 1);
    extensions = !WindowsSays(L"HideFileExt", 1);
    const wstring text = ReadText(SettingsFile());
    for (size_t at = 0; at < text.size();)
    {
        const size_t end = std::min(text.find(L'\n', at), text.size()), cut = text.find(L'=', at);
        if (cut < end)
        {
            const wstring key = text.substr(at, cut - at), value = text.substr(cut + 1, end - cut - 1);
            const int n = _wtoi(value.c_str());
            if (key == L"window") swscanf(value.c_str(), L"%d %d %d %d", &x, &y, &width, &height);
            else if (key == L"maximized") maximized = n;
            else if (key == L"hidden") hidden = n;
            else if (key == L"extensions") extensions = n;
            else if (key == L"preview") preview = n;
            else if (key == L"tests") tests = n;
            else if (key == L"sidebar") sidebar = (float)std::clamp(n, 140, 480);
            else if (key == L"pane") pane = (float)std::clamp(n, 200, 640);
            else if (key == L"columns")
            {
                int c[3] = { 150, 140, 90 };
                swscanf(value.c_str(), L"%d %d %d", &c[0], &c[1], &c[2]);
                for (int i = 0; i < 3; i++) columns[i] = (float)std::clamp(c[i], 60, 400);
            }
            else if (key == L"view") view = ReadView(value.c_str());
            else if (key == L"pin") pins.push_back(value);
            else if (key == L"tab") tabs.push_back(value);
            else if (key == L"current") tab = n;
            else if (key == L"folder")
            {
                const size_t tabAt = value.find(L'\t');
                if (tabAt != wstring::npos) folders[value.substr(0, tabAt)] = ReadView(value.c_str() + tabAt + 1);
            }
        }
        at = end + 1;
    }
}

void Settings::Save() const
{
    auto line = [](const wchar_t* key, const wstring& value) { return key + (L"=" + value) + L"\n"; };
    auto number = [&](const wchar_t* key, int n) { return line(key, std::to_wstring(n)); };
    wstring text = line(L"window", std::to_wstring(x) + L" " + std::to_wstring(y) + L" " + std::to_wstring(width) + L" " + std::to_wstring(height));
    text += number(L"maximized", maximized) + number(L"hidden", hidden) + number(L"extensions", extensions) + number(L"preview", preview) + number(L"tests", tests);
    text += number(L"sidebar", (int)sidebar) + number(L"pane", (int)pane);
    text += line(L"columns", std::to_wstring((int)columns[0]) + L" " + std::to_wstring((int)columns[1]) + L" " + std::to_wstring((int)columns[2]));
    text += line(L"view", ViewText(view));
    for (const wstring& p : pins) text += line(L"pin", p);
    for (const wstring& t : tabs) text += line(L"tab", t);
    text += number(L"current", tab);
    for (const auto& [path, v] : folders) text += line(L"folder", path + L"\t" + ViewText(v));

    std::string bytes(WideCharToMultiByte(CP_UTF8, 0, text.data(), (int)text.size(), nullptr, 0, nullptr, nullptr), 0);
    WideCharToMultiByte(CP_UTF8, 0, text.data(), (int)text.size(), bytes.data(), (int)bytes.size(), nullptr, nullptr);
    // Written beside the old file first, so a power cut can not leave half a file.
    const wstring file = SettingsFile(), fresh = file + L".new";
    HANDLE h = CreateFileW(fresh.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return;
    DWORD written = 0;
    const bool ok = WriteFile(h, bytes.data(), (DWORD)bytes.size(), &written, nullptr) && written == bytes.size();
    CloseHandle(h);
    if (ok) MoveFileExW(fresh.c_str(), file.c_str(), MOVEFILE_REPLACE_EXISTING);
}

static wstring FolderKey(wstring path) { CharLowerBuffW(path.data(), (DWORD)path.size()); return path; }

FolderView Settings::ViewFor(const wstring& path) const
{
    auto found = folders.find(FolderKey(path));
    return found == folders.end() ? view : found->second;
}

void Settings::Remember(const wstring& path, const FolderView& v)
{
    if (folders.size() > 1000) folders.erase(folders.begin());
    folders[FolderKey(path)] = v;
}
