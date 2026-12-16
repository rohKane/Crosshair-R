#pragma once

#include "CrosshairPage.g.h"
#include <thread>

namespace winrt::CrosshairWidget::implementation
{
    // The "Crosshair R" widget: shows the crosshair CrosshairR.exe draws, centered on the screen's center pixel.
    //   LocalState\crosshair\image.png  - from CrosshairR.exe: the crosshair, 1 image pixel = 1 screen pixel
    //   LocalState\crosshair\state.txt  - from CrosshairR.exe: v=<version> cx= cy= (center pixel) ox= oy= show=0/1
    //   LocalState\crosshair\status.txt - to CrosshairR.exe: pid, showing, pinned, click-through, Game Bar open...
    // Waits on a folder-change notification for that folder; no timers. Keeps showing the last crosshair
    // when CrosshairR.exe isn't running.
    struct CrosshairPage : CrosshairPageT<CrosshairPage>
    {
        CrosshairPage();
        ~CrosshairPage();
        void OnNavigatedTo(Windows::UI::Xaml::Navigation::NavigationEventArgs const& e);

    private:
        void StartWatching();
        void StopWatching();
        void Reload();
        fire_and_forget LoadImage(std::string bytes, std::string version);
        fire_and_forget Place(bool recenter);
        bool Position();
        void WriteStatus();
        void Closed();
        void WidgetChanged();
        void UpdateBackground();

        Microsoft::Gaming::XboxGameBar::XboxGameBarWidget m_widget{ nullptr };
        Windows::UI::Core::CoreDispatcher m_dispatcher{ nullptr };
        std::wstring m_dir;
        HANDLE m_change = nullptr, m_stop = nullptr;
        std::thread m_thread;
        std::string m_stateText, m_loadedVersion, m_sentStatus;
        int m_w = 0, m_h = 0, m_cx = 0, m_cy = 0, m_ox = 0, m_oy = 0;
        bool m_show = true, m_haveState = false, m_loading = false, m_placing = false, m_closed = false;
        int m_logs = 0;
        double m_placedX = 0, m_placedY = 0;
        bool m_centered = false;
        double m_centerX = 0, m_centerY = 0; // window position right after we last centered it
    };
}

namespace winrt::CrosshairWidget::factory_implementation
{
    struct CrosshairPage : CrosshairPageT<CrosshairPage, implementation::CrosshairPage>
    {
    };
}
