// A file explorer for Windows.
//   app.exe              the tabs from last time
//   app.exe "C:\folder"  that folder. A file opens its folder.
#include "window.h"

int WINAPI wWinMain(HINSTANCE, HINSTANCE, LPWSTR, int)
{
    if (FAILED(OleInitialize(nullptr))) return 1;
    SetCurrentProcessExplicitAppUserModelID(L"zBashar." APP_NAME_W);
    std::vector<wstring> open;
    int count = 0;
    if (LPWSTR* words = CommandLineToArgvW(GetCommandLineW(), &count))
    {
        for (int i = 1; i < count; i++)
        {
            if (!wcscmp(words[i], L"::pc")) { open.push_back(L""); continue; }
            const wstring path = ResolveTyped(words[i], L"");
            if (!path.empty()) open.push_back(IsFolder(path) ? path : Parent(path));
        }
        LocalFree(words);
    }
    auto window = std::make_unique<Window>();
    if (!window->Create(open)) return 1;
    MSG message;
    while (GetMessageW(&message, nullptr, 0, 0) > 0)
    {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    TerminateProcess(GetCurrentProcess(), 0); // a thumbnail or a sleeping network drive must not keep it alive
    return 0;
}
