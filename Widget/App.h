#pragma once
#include "App.xaml.g.h"

void WidgetLog(std::wstring const& line);

namespace winrt::CrosshairWidget::implementation
{
    struct App : AppT<App>
    {
        App();

        void OnActivated(Windows::ApplicationModel::Activation::IActivatedEventArgs const& args);
        void OnLaunched(Windows::ApplicationModel::Activation::LaunchActivatedEventArgs const&);
        void OnSuspending(IInspectable const&, Windows::ApplicationModel::SuspendingEventArgs const&);

    private:
        Microsoft::Gaming::XboxGameBar::XboxGameBarWidget m_widget{ nullptr };
    };
}
