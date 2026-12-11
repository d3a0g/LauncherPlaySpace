#include <windows.h>
#include <d3d11.h>
#include <wrl/client.h>
#include <chrono>
#include <thread>

using Microsoft::WRL::ComPtr;

LRESULT CALLBACK WindowProcedure(HWND window, UINT message, WPARAM wParam, LPARAM lParam) {
    if (message == WM_DESTROY) {
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(window, message, wParam, lParam);
}

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR, int) {
    WNDCLASSW cls{};
    cls.hInstance = instance;
    cls.lpszClassName = L"PlaySpacePerformanceFixture";
    cls.lpfnWndProc = WindowProcedure;
    if (!RegisterClassW(&cls)) return 10;

    HWND window = CreateWindowW(cls.lpszClassName, L"PlaySpace Performance fixture",
        WS_OVERLAPPEDWINDOW, 32, 32, 420, 270, nullptr, nullptr, instance, nullptr);
    if (!window) return 11;
    ShowWindow(window, SW_SHOWNOACTIVATE);

    DXGI_SWAP_CHAIN_DESC descriptor{};
    descriptor.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    descriptor.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    descriptor.BufferCount = 2;
    descriptor.SampleDesc.Count = 1;
    descriptor.OutputWindow = window;
    descriptor.Windowed = TRUE;
    descriptor.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    ComPtr<IDXGISwapChain> swapChain;
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    HRESULT result = D3D11CreateDeviceAndSwapChain(nullptr, D3D_DRIVER_TYPE_HARDWARE,
        nullptr, 0, nullptr, 0, D3D11_SDK_VERSION, &descriptor, &swapChain,
        &device, nullptr, &context);
    if (FAILED(result)) return 12;

    ComPtr<ID3D11Texture2D> texture;
    ComPtr<ID3D11RenderTargetView> target;
    if (FAILED(swapChain->GetBuffer(0, IID_PPV_ARGS(&texture)))) return 13;
    if (FAILED(device->CreateRenderTargetView(texture.Get(), nullptr, &target))) return 14;

    const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(25);
    for (unsigned frame = 0; std::chrono::steady_clock::now() < deadline; ++frame) {
        const auto nextFrame = std::chrono::steady_clock::now() + std::chrono::milliseconds(16);
        MSG message;
        while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
            if (message.message == WM_QUIT) return 0;
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        float color[] = {0.15f, float(frame % 240) / 300.f, 0.43f, 1.f};
        context->ClearRenderTargetView(target.Get(), color);
        if (FAILED(swapChain->Present(1, 0))) return 15;
        std::this_thread::sleep_until(nextFrame);
    }
    DestroyWindow(window);
    return 0;
}
