// Updates, from the project's own releases on GitHub. This is the only file that goes online.
//
// Next to the program, every release holds a small text with its version and its SHA-256. When that version is newer, the
// program is downloaded, checked against the SHA-256 and put in the place of the old one. Windows does not let a running
// program be overwritten, but it can be renamed, so the old one steps aside. The new one runs from the next start.
#include "app.h"
#include <bcrypt.h>
#include <cstdio>
#include <thread>
#include <winhttp.h>

static const wchar_t* const releases = L"https://github.com/zBashar/Kept/releases";

// 1.4.0-test.2 comes after 1.4.0-test.1 and before 1.4.0.
bool Newer(const wstring& candidate, const wstring& current)
{
    auto parts = [](const wstring& text)
    {
        std::vector<int> n = { 0, 0, 0, INT_MAX };
        swscanf(text.c_str(), L"%d.%d.%d-test.%d", &n[0], &n[1], &n[2], &n[3]);
        return n;
    };
    return parts(candidate) > parts(current);
}

struct Net // closes its handle by itself
{
    HINTERNET h;
    ~Net() { if (h) WinHttpCloseHandle(h); }
};

static bool Fetch(const wstring& url, std::string& body, size_t limit)
{
    wchar_t host[256], path[2048];
    URL_COMPONENTS parts = { sizeof parts };
    parts.lpszHostName = host;
    parts.dwHostNameLength = ARRAYSIZE(host);
    parts.lpszUrlPath = path;
    parts.dwUrlPathLength = ARRAYSIZE(path);
    if (!WinHttpCrackUrl(url.c_str(), 0, 0, &parts)) return false;
    Net session = { WinHttpOpen(APP_NAME_W L"/" APP_VERSION_W, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, nullptr, nullptr, 0) };
    if (!session.h) return false;
    WinHttpSetTimeouts(session.h, 10000, 10000, 15000, 30000);
    Net connection = { WinHttpConnect(session.h, host, parts.nPort, 0) };
    if (!connection.h) return false;
    Net request = { WinHttpOpenRequest(connection.h, L"GET", path, nullptr, nullptr, nullptr, WINHTTP_FLAG_REFRESH | (parts.nScheme == INTERNET_SCHEME_HTTPS ? WINHTTP_FLAG_SECURE : 0)) };
    if (!request.h || !WinHttpSendRequest(request.h, nullptr, 0, nullptr, 0, 0, 0) || !WinHttpReceiveResponse(request.h, nullptr)) return false;
    DWORD status = 0, size = sizeof status, got = 0;
    WinHttpQueryHeaders(request.h, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, nullptr, &status, &size, nullptr);
    if (status != 200) return false;
    body.clear();
    std::vector<char> chunk(64 * 1024);
    while (WinHttpReadData(request.h, chunk.data(), (DWORD)chunk.size(), &got))
    {
        if (!got) return true;
        if (body.size() + got > limit) return false;
        body.append(chunk.data(), got);
    }
    return false;
}

std::string Sha256(const std::string& data)
{
    BCRYPT_ALG_HANDLE kind = nullptr;
    BYTE hash[32] = {};
    if (BCryptOpenAlgorithmProvider(&kind, BCRYPT_SHA256_ALGORITHM, nullptr, 0)) return "";
    const bool ok = !BCryptHash(kind, nullptr, 0, (PUCHAR)data.data(), (ULONG)data.size(), hash, sizeof hash);
    BCryptCloseAlgorithmProvider(kind, 0);
    if (!ok) return "";
    std::string text;
    for (BYTE b : hash) { char two[3]; sprintf(two, "%02x", b); text += two; }
    return text;
}

static std::string Value(const std::string& json, const std::string& name) // enough for {"version":"1.0.0","sha256":"..."}
{
    const std::string start = "\"" + name + "\":\"";
    const size_t at = json.find(start), end = at == std::string::npos ? at : json.find('"', at + start.size());
    return end == std::string::npos ? "" : json.substr(at + start.size(), end - at - start.size());
}

static wstring Aside(const wstring& exe, const wchar_t* what) { return exe + what; }

Update UpdateFrom(const std::vector<wstring>& places, const wstring& exe, const wstring& current, wstring& version)
{
    wstring from;
    std::string hash;
    bool answered = false;
    version = current;
    for (const wstring& place : places)
    {
        std::string about;
        if (!Fetch(place + L"/kept.json", about, 4096)) continue;
        answered = true;
        const std::string v = Value(about, "version");
        const wstring wide(v.begin(), v.end());
        if (!Newer(wide, version)) continue;
        version = wide;
        hash = Value(about, "sha256");
        from = place;
    }
    if (from.empty()) return answered ? Update::Latest : Update::Unreachable;
    std::string program;
    if (!Fetch(from + L"/Kept.exe", program, 64 << 20)) return Update::Unreachable;
    if (hash.size() != 64 || Sha256(program) != hash) return Update::Refused;

    const wstring fresh = Aside(exe, L".new"), old = Aside(exe, L".old");
    HANDLE file = CreateFileW(fresh.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return Update::Blocked;
    DWORD written = 0;
    const bool whole = WriteFile(file, program.data(), (DWORD)program.size(), &written, nullptr) && written == program.size() && FlushFileBuffers(file);
    CloseHandle(file);
    if (whole)
    {
        // Another window may still be running from the older "old" file. Then that one steps aside too.
        if (!DeleteFileW(old.c_str()) && GetLastError() != ERROR_FILE_NOT_FOUND) MoveFileExW(old.c_str(), Aside(exe, (L".old" + std::to_wstring(GetTickCount64())).c_str()).c_str(), 0);
        if (MoveFileExW(exe.c_str(), old.c_str(), 0))
        {
            if (MoveFileExW(fresh.c_str(), exe.c_str(), 0)) return Update::Ready;
            MoveFileExW(old.c_str(), exe.c_str(), 0); // it did not work: the old one goes straight back
        }
    }
    DeleteFileW(fresh.c_str());
    return Update::Blocked;
}

wstring OwnPath()
{
    wchar_t self[2048];
    return wstring(self, GetModuleFileNameW(nullptr, self, ARRAYSIZE(self)));
}

void SweepOldVersions()
{
    const wstring exe = OwnPath(), folder = Parent(exe);
    WIN32_FIND_DATAW found;
    HANDLE h = FindFirstFileW((exe + L".old*").c_str(), &found);
    if (h == INVALID_HANDLE_VALUE) return;
    do DeleteFileW(Join(folder, found.cFileName).c_str()); while (FindNextFileW(h, &found));
    FindClose(h);
}

void UpdateInBackground(HWND window, bool tests, bool asked)
{
    static std::atomic<bool> busy = false;
    if (busy.exchange(true)) return;
    std::thread([=]
    {
        // Only one window at a time. The version is asked of the file, because another window may have updated it already.
        HANDLE one = CreateMutexW(nullptr, FALSE, L"KeptUpdate");
        WaitForSingleObject(one, INFINITE);
        static wstring placed = APP_VERSION_W;
        auto* result = new UpdateResult;
        std::vector<wstring> places = { wstring(releases) + L"/latest/download" };
        if (tests) places.push_back(wstring(releases) + L"/download/test");
        result->asked = asked;
        result->what = UpdateFrom(places, OwnPath(), placed, result->version);
        if (result->what == Update::Ready) placed = result->version;
        else if (result->what == Update::Latest && placed != APP_VERSION_W) result->what = Update::Ready; // waiting for a restart
        ReleaseMutex(one);
        CloseHandle(one);
        busy = false;
        Send(window, WM_UPDATED, 0, result);
    }).detach();
}
