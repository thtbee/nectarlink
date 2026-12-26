// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "app_helpers_internal.h"

#if defined(__linux__) || defined(__APPLE__)
std::atomic<bool> &qtEventLoopRunning()
{
    static std::atomic<bool> running { false };
    return running;
}

#ifdef __linux__
LinuxClipboardWatch &linuxClipboardWatch()
{
    static LinuxClipboardWatch *watch = new LinuxClipboardWatch();
    return *watch;
}
#endif

LinuxTrayState &linuxTray()
{
    static LinuxTrayState *state = new LinuxTrayState();
    return *state;
}

void pushTrayAction(const char *action)
{
    auto &st = linuxTray();
    {
        std::lock_guard<std::mutex> lock(st.mutex);
        st.actions.emplace_back(action);
    }
    st.cv.notify_all();
}
#endif

#if defined(__linux__) || defined(__APPLE__)
// This process's arguments, as the kernel has them.
std::vector<std::string> processArguments()
{
    std::vector<std::string> args;
#ifdef __linux__
    std::ifstream cmdline("/proc/self/cmdline", std::ios::binary);
    std::string arg;
    while (std::getline(cmdline, arg, '\0'))
        args.push_back(arg);
#elif defined(__APPLE__)
    const int argc = *_NSGetArgc();
    char **argv = *_NSGetArgv();
    for (int i = 0; i < argc && argv && argv[i]; ++i)
        args.emplace_back(argv[i]);
#endif
    if (args.empty())
        args.emplace_back("nectarlink");
    return args;
}
#endif
