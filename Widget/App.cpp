#include "pch.h"

#include "App.h"
#include "CrosshairPage.h"
#include <thread>
#include <winstring.h>

using namespace winrt;
using namespace Windows::ApplicationModel;
using namespace Windows::ApplicationModel::Activation;
using namespace Windows::Foundation;
using namespace Windows::UI::Xaml;
using namespace Windows::UI::Xaml::Controls;
using namespace Microsoft::Gaming::XboxGameBar;

// Startup diagnostics: LocalState\widget.log (kept small, overwritten each launch).
void WidgetLog(std::wstring const& line)
{
    static std::wstring path = std::wstring(Windows::Storage::ApplicationData::Current().LocalFolder().Path()) + L"\\widget.log";
    static bool first = true;
    HANDLE h = CreateFile2(path.c_str(), first ? GENERIC_WRITE : FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, first ? CREATE_ALWAYS : OPEN_ALWAYS, nullptr);
    first = false;
    if (h == INVALID_HANDLE_VALUE) return;
    SYSTEMTIME t; GetLocalTime(&t);
    wchar_t stamp[32]; swprintf_s(stamp, L"%02d:%02d:%02d.%03d ", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
    std::string s = winrt::to_string(std::wstring(stamp) + line + L"\r\n");
    DWORD done; WriteFile(h, s.data(), static_cast<DWORD>(s.size()), &done, nullptr);
    CloseHandle(h);
}

extern "C" HRESULT WINAPI RoGetMetaDataFile(HSTRING name, void* dispenser, HSTRING* path, void** import, unsigned* token);

static std::wstring Hex(HRESULT hr)
{
    wchar_t buf[16]; swprintf_s(buf, L"0x%08X", static_cast<unsigned>(hr));
    return buf;
}

static HRESULT QueryWidgetArgs(winrt::Windows::Foundation::IInspectable const& o)
{
    void* p = nullptr;
    HRESULT hr = o.as<::IUnknown>()->QueryInterface(winrt::guid_of<winrt::Microsoft::Gaming::XboxGameBar::IXboxGameBarWidgetActivatedEventArgs>(), &p);
    if (p) static_cast<::IUnknown*>(p)->Release();
    return hr;
}

// Game Bar's launch data comes from Game Bar's process. Tries the ways to read it and logs what happens.
static winrt::Microsoft::Gaming::XboxGameBar::XboxGameBarWidgetActivatedEventArgs GetWidgetArgs(winrt::Windows::ApplicationModel::Activation::IActivatedEventArgs const& e)
{
    using namespace winrt;
    using namespace winrt::Microsoft::Gaming::XboxGameBar;
    if (auto a = e.try_as<XboxGameBarWidgetActivatedEventArgs>()) { WidgetLog(L"args: read directly"); return a; }
    WidgetLog(L"args class " + std::wstring(get_class_name(e)) + L", direct read: " + Hex(QueryWidgetArgs(e)));

    hstring name{ L"Microsoft.Gaming.XboxGameBar.IXboxGameBarWidgetActivatedEventArgs" };
    HSTRING path = nullptr;
    HRESULT hr = RoGetMetaDataFile(static_cast<HSTRING>(get_abi(name)), nullptr, &path, nullptr, nullptr);
    WidgetLog(L"metadata lookup: " + Hex(hr) + L" " + (path ? WindowsGetStringRawBuffer(path, nullptr) : L""));
    if (path) WindowsDeleteString(path);

    try { get_activation_factory<XboxGameBarWidget>(); WidgetLog(L"Game Bar library loaded"); }
    catch (hresult_error const& ex) { WidgetLog(L"Game Bar library failed: " + Hex(ex.code())); }
    if (auto a = e.try_as<XboxGameBarWidgetActivatedEventArgs>()) { WidgetLog(L"args: read after loading the library"); return a; }

    HRESULT mta = E_FAIL;
    try
    {
        auto agile = make_agile(e);
        std::thread([&]
        {
            init_apartment();
            try { mta = QueryWidgetArgs(agile.get()); } catch (hresult_error const& ex) { mta = ex.code(); }
            uninit_apartment();
        }).join();
    }
    catch (hresult_error const& ex) { mta = ex.code(); }
    WidgetLog(L"read from a background thread: " + Hex(mta));
    return nullptr;
}

namespace winrt::CrosshairWidget::implementation
{
    App::App()
    {
        WidgetLog(L"app start");
        InitializeComponent();
        Suspending({ this, &App::OnSuspending });
        UnhandledException([](IInspectable const&, UnhandledExceptionEventArgs const& e)
        {
            WidgetLog(L"unhandled exception: " + std::wstring(e.Message()));
        });
    }

    // Game Bar launches the widget through the ms-gamebarwidget protocol.
    void App::OnActivated(IActivatedEventArgs const& e)
    {
        XboxGameBarWidgetActivatedEventArgs widgetArgs{ nullptr };
        if (e.Kind() == ActivationKind::Protocol)
        {
            auto protocolArgs = e.try_as<IProtocolActivatedEventArgs>();
            if (protocolArgs)
                WidgetLog(L"activated: " + std::wstring(protocolArgs.Uri().AbsoluteUri()));
            if (protocolArgs && protocolArgs.Uri().SchemeName() == L"ms-gamebarwidget")
            {
                widgetArgs = GetWidgetArgs(e);
            }
        }
        else
            WidgetLog(L"activated, kind " + std::to_wstring(static_cast<int>(e.Kind())));
        WidgetLog(widgetArgs ? (widgetArgs.IsLaunchActivation() ? L"widget launch" : L"widget re-activation") : L"not a widget activation");
        if (!widgetArgs || !widgetArgs.IsLaunchActivation())
            return;

        Frame rootFrame;
        Window::Current().Content(rootFrame);
        XboxGameBarWidget widget{ nullptr };
        try
        {
            widget = XboxGameBarWidget(widgetArgs, Window::Current().CoreWindow(), rootFrame);
            WidgetLog(L"connected to Game Bar");
        }
        catch (hresult_error const& ex)
        {
            WidgetLog(L"XboxGameBarWidget failed: " + std::wstring(ex.message()));
            throw;
        }
        m_widget = widget;
        bool ok = rootFrame.Navigate(xaml_typename<CrosshairWidget::CrosshairPage>(), widget);
        WidgetLog(ok ? L"page shown" : L"navigation failed");
        auto token = std::make_shared<event_token>();
        *token = Window::Current().Closed([this, token](auto&&, auto&&)
        {
            m_widget = nullptr;
            Window::Current().Closed(*token);
        });
        Window::Current().Activate();
    }

    // Launched from the Start menu instead of Game Bar: show a short explanation.
    void App::OnLaunched(LaunchActivatedEventArgs const&)
    {
        if (!Window::Current().Content())
        {
            TextBlock text;
            text.Text(L"Crosshair R is an Xbox Game Bar widget.\nPress Win + G, open the Widgets menu and pick \"Crosshair R\". Choose and design crosshairs in the Crosshair R app.");
            text.Margin(ThicknessHelper::FromUniformLength(24));
            text.TextWrapping(TextWrapping::Wrap);
            Window::Current().Content(text);
        }
        Window::Current().Activate();
    }

    void App::OnSuspending(IInspectable const&, SuspendingEventArgs const&)
    {
        m_widget = nullptr;
    }
}
