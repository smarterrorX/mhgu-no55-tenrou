/* Opt-in Windows engine module. Run once after ui_init and before boot.
 * No mod, load-order or save file is opened by the module. */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <wincrypt.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include "engine_module_api.h"

#if !defined(_WIN64) || !defined(__x86_64__)
#error This build requires Windows x64
#endif
_Static_assert(sizeof(WORKER_SHA256) == 65, "Expected a 64-digit SHA-256 string");
MHGU_ENGINE_MODULE_EXPORT const uint32_t mhgu_engine_module_api = MHGU_ENGINE_MODULE_API;

static void stop(const MhguHost *host, const char *reason, const wchar_t *detail) {
    host->log("[No55 Equipment] blocked: %s\n", reason);
    if (detail) MessageBoxW(NULL, detail, L"雷番装备保护 · 已取消本次启动",
                            MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
    /* Returning false from entry would let the engine continue without checking. */
    ExitProcess(30);
}

static bool folder(const wchar_t *path) {
    DWORD attr = GetFileAttributesW(path);
    return attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY)
           && !(attr & FILE_ATTRIBUTE_REPARSE_POINT);
}

/* The Windows port supplies module_dir and g_save_dir in the ANSI code page. */
static bool absolute(const char *s, wchar_t out[MAX_PATH]) {
    wchar_t buf[MAX_PATH];
    if (!s || !*s || !MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, s, -1, buf, MAX_PATH)
        || wcspbrk(buf, L"\"\r\n")) return false;
    DWORD n = GetFullPathNameW(buf, MAX_PATH, out, NULL);
    if (n < 4 || n >= MAX_PATH || out[1] != L':' || out[2] != L'\\') return false;
    /* No backslash before the closing quote in the child command line. */
    while (n > 3 && out[n-1] == L'\\') out[--n] = 0;
    return n > 3;
}

static bool paths(const MhguHost *host, wchar_t worker[MAX_PATH], wchar_t save[MAX_PATH]) {
    wchar_t root[MAX_PATH], cwd[MAX_PATH], module[MAX_PATH];
    DWORD n = GetModuleFileNameW(NULL, root, MAX_PATH);
    if (!n || n >= MAX_PATH) return false;
    wchar_t *sep = wcsrchr(root, L'\\');
    if (!sep || _wcsicmp(sep + 1, L"mhgurecomp.exe")) return false;
    *sep = 0;
    n = GetCurrentDirectoryW(MAX_PATH, cwd);
    if (!n || n >= MAX_PATH || _wcsicmp(root, cwd) || !folder(root)
        || !absolute(host->module_dir, module)) return false;
    if (wcslen(root) + sizeof(L"\\engine_modules\\No55Equipment\\EquipmentCheck.exe") / sizeof(wchar_t)
        > MAX_PATH) return false;
    wcscat(wcscpy(worker, root), L"\\engine_modules");
    if (!folder(worker)) return false;
    wcscat(worker, L"\\No55Equipment");
    if (!folder(worker) || _wcsicmp(worker, module)) return false;
    wcscat(worker, L"\\EquipmentCheck.exe");

    /* Runtime 0.23.5 may have fallen back from an invalid SaveLocation. The
     * filesystem service applies MHGU_SAVE_DIR after this callback. */
    const char *const *actual = (const char *const *)GetProcAddress(GetModuleHandleW(NULL), "g_save_dir");
    const char *override = getenv("MHGU_SAVE_DIR");
    return actual && absolute(override ? override : *actual, save);
}

static bool verified(HANDLE file) {
    BY_HANDLE_FILE_INFORMATION info;
    HCRYPTPROV provider = 0;
    HCRYPTHASH hash = 0;
    BYTE buf[32768], digest[32];
    DWORD n, size = sizeof digest;
    bool ok = false;
    if (!GetFileInformationByHandle(file, &info) || info.nNumberOfLinks != 1
        || (info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY))
        || !CryptAcquireContextW(&provider, NULL, NULL, PROV_RSA_AES, CRYPT_VERIFYCONTEXT)) return false;
    if (!CryptCreateHash(provider, CALG_SHA_256, 0, 0, &hash)) goto done;
    for (;;) {
        if (!ReadFile(file, buf, sizeof buf, &n, NULL)) goto done;
        if (!n) break;
        if (!CryptHashData(hash, buf, n, 0)) goto done;
    }
    if (!CryptGetHashParam(hash, HP_HASHVAL, digest, &size, 0) || size != sizeof digest) goto done;
    char hex[65];
    for (unsigned i = 0; i < sizeof digest; ++i)
        snprintf(hex + 2*i, 3, "%02x", (unsigned)digest[i]);
    ok = !_stricmp(hex, WORKER_SHA256);
done:
    if (hash) CryptDestroyHash(hash);
    CryptReleaseContext(provider, 0);
    return ok;
}

MHGU_ENGINE_MODULE_EXPORT bool mhgu_engine_module_entry(const MhguHost *host, MhguEngineModule *out) {
    wchar_t worker[MAX_PATH], save[MAX_PATH], cmd[2*MAX_PATH+64];
    if (host->api != 1 || !host->port_version || strcmp(host->port_version, "0.23.5"))
        stop(host, "unsupported port", L"此版本仅支持 MHGURecomp 0.23.5，请更新装备助手后重试。");
    if (!paths(host, worker, save))
        stop(host, "unexpected path", L"无法核实游戏目录、引擎模块或存档位置，请检查安装和路径设置。");

    /* Keep the verified image open without write/delete sharing through startup. */
    HANDLE file = CreateFileW(worker, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING,
                              FILE_FLAG_OPEN_REPARSE_POINT, NULL);
    if (file == INVALID_HANDLE_VALUE || !verified(file))
        stop(host, "worker verification", L"装备检查程序缺失或校验失败，请用原安装包修复后重试。");
    _snwprintf(cmd, sizeof cmd / sizeof *cmd, L"\"%ls\" --parent %lu --save \"%ls\"",
               worker, GetCurrentProcessId(), save);
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi = {0};
    DWORD code = 1;
    si.cb = sizeof si;
    host->log("[No55 Equipment] preflight started\n");
    if (!CreateProcessW(worker, cmd, NULL, NULL, FALSE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi))
        stop(host, "worker creation", L"无法启动装备检查程序，请检查安装和文件访问权限。");
    CloseHandle(pi.hThread);
    bool done = WaitForSingleObject(pi.hProcess, INFINITE) == WAIT_OBJECT_0
                && GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    CloseHandle(file);
    if (!done || code != 0)
        stop(host, "preflight failed", done && code == 20 ? NULL :
             L"装备检查未通过，请保留原有存档和备份，检查装备助手与模组版本。");
    out->name = "No55 Equipment";
    host->log("[No55 Equipment] preflight passed\n");
    return true;
}
