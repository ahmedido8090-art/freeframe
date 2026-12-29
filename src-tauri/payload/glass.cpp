// Glass for the Start menu and the pop-up panels.
//
// Windows loads this into its own interface processes through
// InitializeXamlDiagnosticsEx, the inspection API that UI debuggers use. It
// hooks no functions and patches no code: it is told about interface elements and
// gives the background ones an acrylic brush. Restarting the process undoes it.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <ocidl.h>
#include <xamlom.h>
#undef GetCurrentTime

#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.Core.h>
#include <winrt/Windows.UI.Xaml.h>
#include <winrt/Windows.UI.Xaml.Controls.h>
#include <winrt/Windows.UI.Xaml.Media.h>

#include <cstdio>
#include <string>
#include <vector>

#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "oleaut32.lib")
#pragma comment(lib, "windowsapp.lib")

namespace wux = winrt::Windows::UI::Xaml;

// {6F3B1E52-9C1D-4C7A-9E55-2B7A0D4F8A11}; the same value is in inject.rs
static const CLSID CLSID_Glass = {0x6f3b1e52, 0x9c1d, 0x4c7a, {0x9e, 0x55, 0x2b, 0x7a, 0x0d, 0x4f, 0x8a, 0x11}};

struct Settings {
    unsigned r = 30, g = 27, b = 23;
    double tint = 0.25;
    bool log = false;
    std::vector<std::wstring> names;
} settings;

// "rgb=1e1b17;tint=25;log=0;names=AcrylicBorder,AcrylicOverlay"
static void parse(const std::wstring& text) {
    size_t at = 0;
    while (at < text.size()) {
        size_t end = text.find(L';', at);
        if (end == std::wstring::npos) end = text.size();
        std::wstring part = text.substr(at, end - at);
        at = end + 1;
        size_t eq = part.find(L'=');
        if (eq == std::wstring::npos) continue;
        std::wstring key = part.substr(0, eq), value = part.substr(eq + 1);
        if (key == L"rgb") {
            unsigned v = wcstoul(value.c_str(), nullptr, 16);
            settings.r = (v >> 16) & 255; settings.g = (v >> 8) & 255; settings.b = v & 255;
        } else if (key == L"tint") {
            settings.tint = wcstoul(value.c_str(), nullptr, 10) / 100.0;
        } else if (key == L"log") {
            settings.log = value == L"1";
        } else if (key == L"names") {
            for (size_t a = 0; a < value.size();) {
                size_t c = value.find(L',', a);
                if (c == std::wstring::npos) c = value.size();
                settings.names.push_back(value.substr(a, c - a));
                a = c + 1;
            }
        }
    }
}

// Written to the process's own temp folder, the one place it may write.
static void note(const std::wstring& line) {
    if (!settings.log) return;
    wchar_t dir[MAX_PATH];
    if (!GetTempPathW(MAX_PATH, dir)) return;
    FILE* f = nullptr;
    if (_wfopen_s(&f, (std::wstring(dir) + L"freeframe-glass.log").c_str(), L"a, ccs=UTF-8") || !f) return;
    fwprintf(f, L"%s\n", line.c_str());
    fclose(f);
}

static wux::Media::Brush brush() {
    wux::Media::AcrylicBrush acrylic;
    acrylic.BackgroundSource(wux::Media::AcrylicBackgroundSource::HostBackdrop);
    winrt::Windows::UI::Color tint{255, static_cast<uint8_t>(settings.r), static_cast<uint8_t>(settings.g), static_cast<uint8_t>(settings.b)};
    acrylic.TintColor(tint);
    acrylic.TintOpacity(settings.tint);
    acrylic.TintLuminosityOpacity(settings.tint);
    tint.A = 200;
    acrylic.FallbackColor(tint);
    return acrylic;
}

static void paint(wux::FrameworkElement const& element) {
    if (auto border = element.try_as<wux::Controls::Border>()) border.Background(brush());
    else if (auto panel = element.try_as<wux::Controls::Panel>()) panel.Background(brush());
    else if (auto control = element.try_as<wux::Controls::Control>()) control.Background(brush());
    else return;
    note(L"painted " + std::wstring(element.Name()));
}

struct Tap : IObjectWithSite, IVisualTreeServiceCallback2 {
    LONG refs = 1;
    IVisualTreeService3* tree = nullptr;
    IXamlDiagnostics* diagnostics = nullptr;

    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** out) override {
        if (id == IID_IUnknown || id == __uuidof(IObjectWithSite)) *out = static_cast<IObjectWithSite*>(this);
        else if (id == __uuidof(IVisualTreeServiceCallback) || id == __uuidof(IVisualTreeServiceCallback2))
            *out = static_cast<IVisualTreeServiceCallback2*>(this);
        else { *out = nullptr; return E_NOINTERFACE; }
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return InterlockedIncrement(&refs); }
    ULONG STDMETHODCALLTYPE Release() override {
        ULONG left = InterlockedDecrement(&refs);
        if (!left) delete this;
        return left;
    }

    static DWORD WINAPI advise(void* self) {
        Tap* tap = static_cast<Tap*>(self);
        HRESULT com = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        HRESULT hr = tap->tree->AdviseVisualTreeChange(tap);
        note(L"advise " + std::to_wstring(hr));
        tap->Release();
        if (SUCCEEDED(com)) CoUninitialize();
        return 0;
    }

    HRESULT STDMETHODCALLTYPE SetSite(IUnknown* site) override {
        if (!site) return S_OK;
        if (FAILED(site->QueryInterface(IID_PPV_ARGS(&tree))) || FAILED(site->QueryInterface(IID_PPV_ARGS(&diagnostics))))
            return E_FAIL;
        BSTR data = nullptr;
        if (SUCCEEDED(diagnostics->GetInitializationData(&data)) && data) {
            parse(data);
            SysFreeString(data);
        }
        // advising from this thread would wait on itself
        AddRef();
        if (HANDLE thread = CreateThread(nullptr, 0, advise, this, 0, nullptr)) CloseHandle(thread);
        else Release();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetSite(REFIID id, void** out) override {
        return tree ? tree->QueryInterface(id, out) : E_FAIL;
    }

    HRESULT STDMETHODCALLTYPE OnVisualTreeChange(ParentChildRelation, VisualElement element, VisualMutationType change) override {
        if (change != Add) return S_OK;
        std::wstring name = element.Name ? element.Name : L"";
        if (settings.log && !name.empty()) note(std::wstring(element.Type ? element.Type : L"?") + L" # " + name);
        bool wanted = false;
        for (auto const& n : settings.names) wanted = wanted || n == name;
        if (!wanted) return S_OK;
        // an exception must never reach the host process
        try {
            winrt::Windows::Foundation::IInspectable object{nullptr};
            if (FAILED(diagnostics->GetIInspectableFromHandle(element.Handle, reinterpret_cast<::IInspectable**>(winrt::put_abi(object)))))
                return S_OK;
            if (auto found = object.try_as<wux::FrameworkElement>()) {
                paint(found);
                // once more after the panel's own styles have been applied
                found.Dispatcher().RunAsync(winrt::Windows::UI::Core::CoreDispatcherPriority::Low, [found] {
                    try { paint(found); } catch (...) {}
                });
            }
        } catch (...) {
            note(L"failed on " + name);
        }
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnElementStateChanged(InstanceHandle, VisualElementState, LPCWSTR) override { return S_OK; }
};

struct Factory : IClassFactory {
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** out) override {
        if (id == IID_IUnknown || id == IID_IClassFactory) { *out = this; return S_OK; }
        *out = nullptr;
        return E_NOINTERFACE;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return 2; }
    ULONG STDMETHODCALLTYPE Release() override { return 1; }
    HRESULT STDMETHODCALLTYPE CreateInstance(IUnknown* outer, REFIID id, void** out) override {
        if (outer) return CLASS_E_NOAGGREGATION;
        Tap* tap = new (std::nothrow) Tap();
        if (!tap) return E_OUTOFMEMORY;
        HRESULT hr = tap->QueryInterface(id, out);
        tap->Release();
        return hr;
    }
    HRESULT STDMETHODCALLTYPE LockServer(BOOL) override { return S_OK; }
};

extern "C" HRESULT __stdcall DllGetClassObject(REFCLSID clsid, REFIID id, void** out) {
    static Factory factory;
    if (clsid != CLSID_Glass) return CLASS_E_CLASSNOTAVAILABLE;
    return factory.QueryInterface(id, out);
}

extern "C" HRESULT __stdcall DllCanUnloadNow() { return S_FALSE; }
