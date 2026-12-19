#pragma once

#include <IHooks.h>
#include <Tools.h>
#include <atomic>
#include <cstdio>

namespace AsaSteamShutdown {
// The Steam task thread can still enter OnlineTick while the game thread
// releases Steamworks. Do not hold a lock across engine or Steam callbacks.
inline std::atomic<bool> unloading{false};
inline std::atomic<unsigned> activeTicks{0};

struct TickScope {
    TickScope() { ++activeTicks; }
    ~TickScope() {
        if (--activeTicks == 0 && unloading.load()) activeTicks.notify_all();
    }
};

DECLARE_HOOK(SteamTick, void, void* worker) {
    if (unloading.load()) return;
    TickScope tick;
    if (!unloading.load()) SteamTick_original(worker);
}

DECLARE_HOOK(UnloadModules, void, void* manager) {
    // Only the engine's final unload closes admission. A save, a failed
    // stop request or an individual player's disconnect must leave it open.
    unloading.store(true);
    while (const auto pending = activeTicks.load()) activeTicks.wait(pending);
    UnloadModules_original(manager);
}

inline void Install() noexcept {
    try {
        const auto proxy = GetModuleHandleA((AsaApi::Tools::GetCurrentDir() + "\\version.dll").c_str());
        using Supports = BOOL (WINAPI*)();
        const auto supports = proxy ? reinterpret_cast<Supports>(GetProcAddress(proxy, "LgsmSupportsSteamShutdown")) : nullptr;
        if (!supports || !supports()) return;

        auto& hooks = AsaApi::GetHooks();
        if (hooks.SetHook("FModuleManager.UnloadModulesAtShutdown()", &Hook_UnloadModules, &UnloadModules_original) &&
            hooks.SetHook("FOnlineAsyncTaskManagerSteam.OnlineTick()", &Hook_SteamTick, &SteamTick_original)) {
            std::fputs("LGSM_ARK_TOOLS: Steam shutdown synchronization enabled.\n", stderr);
            return;
        }
    } catch (...) {
        // Never let a failed optional registration evict a plugin with live callbacks.
    }
    std::fputs("LGSM_ARK_TOOLS: Steam shutdown synchronization unavailable.\n", stderr);
}
}
