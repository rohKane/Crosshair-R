#include "pch.h"
#include "CrosshairPage.h"
void WidgetLog(std::wstring const& line); // App.cpp
#if __has_include("CrosshairPage.g.cpp")
#include "CrosshairPage.g.cpp"
#endif

#include <cmath>
#include <cstring>
#include <map>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.Xaml.Media.h>

using namespace winrt;
using namespace Windows::Foundation;
using namespace Windows::Graphics::Display;
using namespace Windows::Storage;
using namespace Windows::Storage::Streams;
using namespace Windows::UI::Core;
using namespace Windows::UI::Xaml;
using namespace Windows::UI::Xaml::Controls;
using namespace Windows::UI::Xaml::Media;
using namespace Windows::UI::Xaml::Media::Imaging;
using namespace Windows::UI::Xaml::Navigation;
using namespace Microsoft::Gaming::XboxGameBar;

namespace
{
    constexpr double kSlack = 8; // spare room around the crosshair inside the widget window, in view pixels

    // CrosshairR.exe replaces these files at any moment
    bool ReadAll(std::wstring const& path, std::string& out)
    {
        CREATEFILE2_EXTENDED_PARAMETERS p{ sizeof(p) };
        p.dwFileAttributes = FILE_ATTRIBUTE_NORMAL;
        HANDLE h = CreateFile2(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, OPEN_EXISTING, &p);
        if (h == INVALID_HANDLE_VALUE) return false;
        LARGE_INTEGER size{};
        bool ok = GetFileSizeEx(h, &size) && size.QuadPart < 16 * 1024 * 1024;
        if (ok)
        {
            out.resize(static_cast<size_t>(size.QuadPart));
            DWORD done = 0;
            ok = out.empty() || (ReadFile(h, out.data(), static_cast<DWORD>(out.size()), &done, nullptr) && done == out.size());
        }
        CloseHandle(h);
        return ok;
    }

    // Written to a temp file, then renamed over, so CrosshairR.exe never reads half of it.
    bool WriteReplace(std::wstring const& path, std::string const& text)
    {
        std::wstring tmp = path + L".tmp";
        CREATEFILE2_EXTENDED_PARAMETERS p{ sizeof(p) };
        p.dwFileAttributes = FILE_ATTRIBUTE_NORMAL;
        HANDLE h = CreateFile2(tmp.c_str(), GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_DELETE, CREATE_ALWAYS, &p);
        if (h == INVALID_HANDLE_VALUE) return false;
        DWORD done = 0;
        bool ok = WriteFile(h, text.data(), static_cast<DWORD>(text.size()), &done, nullptr) && done == text.size();
        CloseHandle(h);
        return ok && MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING);
    }

    std::map<std::string, std::string> Parse(std::string const& text)
    {
        std::map<std::string, std::string> kv;
        size_t pos = 0;
        while (pos < text.size())
        {
            size_t end = text.find('\n', pos);
            if (end == std::string::npos) end = text.size();
            std::string line = text.substr(pos, end - pos);
            pos = end + 1;
            while (!line.empty() && (line.back() == '\r' || line.back() == ' ')) line.pop_back();
            size_t eq = line.find('=');
            if (eq != std::string::npos) kv[line.substr(0, eq)] = line.substr(eq + 1);
        }
        return kv;
    }

    int Int(std::map<std::string, std::string> const& kv, char const* key)
    {
        auto it = kv.find(key);
        return it == kv.end() ? 0 : atoi(it->second.c_str());
    }

    void TrimMemory()
    {
        SetProcessWorkingSetSize(GetCurrentProcess(), static_cast<SIZE_T>(-1), static_cast<SIZE_T>(-1));
    }
}

namespace winrt::CrosshairWidget::implementation
{
    CrosshairPage::CrosshairPage()
    {
        InitializeComponent();
        m_dir = std::wstring(ApplicationData::Current().LocalFolder().Path()) + L"\\crosshair";
        CreateDirectoryW(m_dir.c_str(), nullptr);
        // This widget's window (a view of its own) closing: tell CrosshairR.exe, so it can take over.
        Window::Current().Closed([weak = get_weak()](auto&&, auto&&)
        {
            if (auto self = weak.get()) self->Closed();
        });
    }

    CrosshairPage::~CrosshairPage()
    {
        StopWatching();
    }

    void CrosshairPage::Closed()
    {
        if (m_closed) return;
        m_closed = true;
        StopWatching();
        WriteStatus();
        m_widget = nullptr;
    }

    void CrosshairPage::OnNavigatedTo(NavigationEventArgs const& e)
    {
        m_widget = e.Parameter().try_as<XboxGameBarWidget>();
        m_dispatcher = Dispatcher();
        WidgetLog(m_widget ? L"crosshair: got the widget" : L"crosshair: no widget object");
        if (m_widget)
        {
            auto onChange = [weak = get_weak()](auto&&, auto&&)
            {
                if (auto self = weak.get())
                    self->m_dispatcher.RunAsync(CoreDispatcherPriority::Normal, [weak]
                    {
                        if (auto s = weak.get(); s && !s->m_closed) s->WidgetChanged();
                    });
            };
            m_widget.WindowBoundsChanged(onChange);
            m_widget.PinnedChanged(onChange);
            m_widget.ClickThroughEnabledChanged(onChange);
            m_widget.GameBarDisplayModeChanged(onChange);
            m_widget.VisibleChanged(onChange);
        }
        StartWatching();
        Reload();
        UpdateBackground();
        WriteStatus();
    }

    // Game Bar opened or closed, the widget was pinned, moved, resized... If it was moved, it goes back to the
    // middle (the crosshair is on the center pixel either way, as long as the center is inside the window).
    void CrosshairPage::WidgetChanged()
    {
        WriteStatus();
        UpdateBackground();
        if (m_placing || !m_widget) return;
        auto b = m_widget.WindowBounds();
        bool moved = m_centered && (std::abs(b.X - m_centerX) > 0.5 || std::abs(b.Y - m_centerY) > 0.5);
        bool fits = Position();
        if (!fits || moved) Place(true);
    }

    // A see-through dark background while Game Bar is open, so you can see and move the window.
    void CrosshairPage::UpdateBackground()
    {
        bool open = m_widget && m_widget.GameBarDisplayMode() == XboxGameBarDisplayMode::Foreground;
        if (open) Background(SolidColorBrush(Windows::UI::ColorHelper::FromArgb(0x33, 0x10, 0x12, 0x16)));
        else Background(SolidColorBrush(Windows::UI::Colors::Transparent()));
    }

    void CrosshairPage::StartWatching()
    {
        m_change = FindFirstChangeNotificationW(m_dir.c_str(), FALSE, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE);
        if (m_change == INVALID_HANDLE_VALUE) { m_change = nullptr; WidgetLog(L"crosshair: can't watch the folder"); return; }
        m_stop = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        HANDLE change = m_change, stop = m_stop;
        auto dispatcher = m_dispatcher;
        auto weak = get_weak();
        m_thread = std::thread([change, stop, dispatcher, weak]
        {
            HANDLE handles[] = { change, stop };
            while (WaitForMultipleObjects(2, handles, FALSE, INFINITE) == WAIT_OBJECT_0)
            {
                dispatcher.RunAsync(CoreDispatcherPriority::Normal, [weak]
                {
                    if (auto s = weak.get(); s && !s->m_closed) s->Reload();
                });
                if (!FindNextChangeNotification(change)) break;
            }
        });
    }

    void CrosshairPage::StopWatching()
    {
        if (m_stop) SetEvent(m_stop);
        if (m_thread.joinable()) m_thread.join();
        if (m_change) FindCloseChangeNotification(m_change);
        if (m_stop) CloseHandle(m_stop);
        m_change = m_stop = nullptr;
    }

    // state.txt changed (or anything else in the folder: cheap to check)
    void CrosshairPage::Reload()
    {
        std::string text;
        if (!ReadAll(m_dir + L"\\state.txt", text) || text == m_stateText)
        {
            if (!m_haveState) Hint().Visibility(m_widget && m_widget.GameBarDisplayMode() == XboxGameBarDisplayMode::Foreground ? Visibility::Visible : Visibility::Collapsed);
            return;
        }
        m_stateText = text;
        auto kv = Parse(text);
        m_haveState = true;
        Hint().Visibility(Visibility::Collapsed);
        m_show = Int(kv, "show") != 0;
        int w = Int(kv, "w"), h = Int(kv, "h");
        bool moved = Int(kv, "cx") != m_cx || Int(kv, "cy") != m_cy || Int(kv, "ox") != m_ox || Int(kv, "oy") != m_oy;
        m_cx = Int(kv, "cx"); m_cy = Int(kv, "cy"); m_ox = Int(kv, "ox"); m_oy = Int(kv, "oy");
        std::string version = kv["v"];
        Mark().Visibility(m_show && !m_loadedVersion.empty() ? Visibility::Visible : Visibility::Collapsed);
        if (version != m_loadedVersion && !m_loading && w > 0 && h > 0)
        {
            std::string bytes;
            if (ReadAll(m_dir + L"\\image.png", bytes) && bytes.size() > 33)
            {
                m_w = w; m_h = h;
                LoadImage(std::move(bytes), version);
                return;
            }
        }
        if (moved && !m_placing && !Position()) Place(true);
        WriteStatus();
    }

    fire_and_forget CrosshairPage::LoadImage(std::string bytes, std::string version)
    {
        auto self = get_strong();
        m_loading = true;
        bool sizeChanged = false;
        try
        {
            InMemoryRandomAccessStream stream;
            Buffer buffer(static_cast<uint32_t>(bytes.size()));
            std::memcpy(buffer.data(), bytes.data(), bytes.size());
            buffer.Length(static_cast<uint32_t>(bytes.size()));
            co_await stream.WriteAsync(buffer);
            stream.Seek(0);
            BitmapImage bmp;
            co_await bmp.SetSourceAsync(stream);
            double px = DisplayInformation::GetForCurrentView().RawPixelsPerViewPixel();
            m_w = bmp.PixelWidth(); m_h = bmp.PixelHeight();
            sizeChanged = std::abs(Mark().Width() - m_w / px) > 0.01 || std::abs(Mark().Height() - m_h / px) > 0.01;
            Mark().Width(m_w / px);
            Mark().Height(m_h / px);
            Mark().Source(bmp);
            m_loadedVersion = version;
            Mark().Visibility(m_show ? Visibility::Visible : Visibility::Collapsed);
        }
        catch (hresult_error const& ex)
        {
            WidgetLog(L"crosshair: image load failed: " + std::wstring(ex.message()));
        }
        m_loading = false;
        if (m_closed) co_return;
        // A new size may not fit the window any more: resize and center it again.
        if (sizeChanged || !Position() || !m_centered) Place(true);
        else WriteStatus();
        TrimMemory();
    }

    // Sizes the widget window to the crosshair (plus spare room), centers it, then places the image.
    fire_and_forget CrosshairPage::Place(bool recenter)
    {
        auto self = get_strong();
        if (!m_widget || m_placing) co_return;
        m_placing = true;
        try
        {
            double px = DisplayInformation::GetForCurrentView().RawPixelsPerViewPixel();
            // Big enough for the crosshair; otherwise keep the size you gave it. Even sizes, so centering
            // lands on whole pixels.
            double need = std::ceil(std::max(m_w, m_h) / px) + 2 * kSlack;
            auto b = m_widget.WindowBounds();
            auto even = [](double v) { double r = std::ceil(v - 0.01); return std::fmod(r, 2.0) != 0 ? r + 1 : r; };
            double w = even(std::max<double>(b.Width, need)), h = even(std::max<double>(b.Height, need));
            if (std::abs(b.Width - w) > 0.01 || std::abs(b.Height - h) > 0.01)
            {
                bool ok = co_await m_widget.TryResizeWindowAsync(Size(static_cast<float>(w), static_cast<float>(h)));
                WidgetLog(L"crosshair: resize to " + std::to_wstring(w) + L"x" + std::to_wstring(h) + (ok ? L" ok" : L" refused"));
            }
            if (recenter && m_widget)
            {
                co_await m_widget.CenterWindowAsync();
                if (m_widget)
                {
                    auto c = m_widget.WindowBounds();
                    m_centerX = c.X; m_centerY = c.Y; m_centered = true;
                    WidgetLog(L"crosshair: centered at " + std::to_wstring(c.X) + L"," + std::to_wstring(c.Y));
                }
            }
        }
        catch (hresult_error const& ex)
        {
            WidgetLog(L"crosshair: placing failed: " + std::wstring(ex.message()));
        }
        m_placing = false;
        if (m_closed) co_return;
        if (!Position()) WidgetLog(L"crosshair: still doesn't fit after centering");
        WriteStatus();
        TrimMemory();
    }

    // Puts the image's center pixel on the screen's center pixel, inside the widget window.
    // Returns false if that spot isn't inside the window (it needs centering).
    bool CrosshairPage::Position()
    {
        if (!m_widget || m_w <= 0) return true;
        auto di = DisplayInformation::GetForCurrentView();
        double px = di.RawPixelsPerViewPixel();
        int screenW = static_cast<int>(di.ScreenWidthInRawPixels()), screenH = static_cast<int>(di.ScreenHeightInRawPixels());
        auto b = m_widget.WindowBounds();
        // Window bounds are in view pixels, from the screen's top-left corner.
        double left = std::round((screenW / 2 + m_ox - m_cx) - b.X * px);
        double top = std::round((screenH / 2 + m_oy - m_cy) - b.Y * px);
        if (m_logs < 6)
        {
            ++m_logs;
            WidgetLog(L"crosshair: bounds " + std::to_wstring(b.X) + L"," + std::to_wstring(b.Y) + L" " + std::to_wstring(b.Width) + L"x" +
                      std::to_wstring(b.Height) + L", scale " + std::to_wstring(px) + L", screen " + std::to_wstring(screenW) + L"x" +
                      std::to_wstring(screenH) + L", image at " + std::to_wstring(left) + L"," + std::to_wstring(top) + L" px");
        }
        Canvas::SetLeft(Mark(), left / px);
        Canvas::SetTop(Mark(), top / px);
        m_placedX = left; m_placedY = top;
        double winW = b.Width * px, winH = b.Height * px;
        return left >= 0 && top >= 0 && left + m_w <= winW + 0.5 && top + m_h <= winH + 0.5;
    }

    void CrosshairPage::WriteStatus()
    {
        bool open = m_widget && m_widget.GameBarDisplayMode() == XboxGameBarDisplayMode::Foreground;
        bool pinned = m_widget && m_widget.Pinned();
        bool showing = !m_closed && m_widget && (pinned || open);
        std::string s = "pid=" + std::to_string(GetCurrentProcessId()) +
            "\r\nshowing=" + (showing ? "1" : "0") +
            "\r\npinned=" + (pinned ? "1" : "0") +
            "\r\nclickthrough=" + (m_widget && m_widget.ClickThroughEnabled() ? "1" : "0") +
            "\r\ngamebar=" + (open ? "open" : "closed") +
            "\r\nimage=" + m_loadedVersion + "\r\n";
        if (m_widget)
        {
            auto b = m_widget.WindowBounds();
            auto di = DisplayInformation::GetForCurrentView();
            s += "bounds=" + std::to_string(b.X) + "," + std::to_string(b.Y) + "," + std::to_string(b.Width) + "," + std::to_string(b.Height) +
                 "\r\nscale=" + std::to_string(di.RawPixelsPerViewPixel()) +
                 "\r\nscreen=" + std::to_string(di.ScreenWidthInRawPixels()) + "," + std::to_string(di.ScreenHeightInRawPixels()) +
                 "\r\nplaced=" + std::to_string(static_cast<int>(m_placedX)) + "," + std::to_string(static_cast<int>(m_placedY)) + "\r\n";
        }
        if (s == m_sentStatus) return;
        if (WriteReplace(m_dir + L"\\status.txt", s)) m_sentStatus = s;
    }
}
