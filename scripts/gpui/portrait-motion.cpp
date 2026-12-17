// Windows-only QA instrument. Sample actual compositor updates; copy only the
// model rectangle from our foreground test window, not the rest of the desktop.
// The cursor trajectory is outside the crop so cursor-only updates never count.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <mmsystem.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <filesystem>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>
using Microsoft::WRL::ComPtr;
static long long tick(){LARGE_INTEGER n;QueryPerformanceCounter(&n);return n.QuadPart;}
static void check(HRESULT hr,const char* what){if(FAILED(hr))throw std::runtime_error(std::string(what)+" HRESULT "+std::to_string((long)hr));}
struct Input{double time;int phase,x,y;};
struct Present{double present,sampled;uint64_t hash;UINT accumulated;};
static int run(HWND hwnd,int x,int y,int w,int h,const std::filesystem::path& out,bool physical,bool circle){
    if(w<30||h<30||w>1300||h>1300||GetForegroundWindow()!=hwnd) throw std::runtime_error("Test portrait not foreground or invalid size");
    RECT win;GetWindowRect(hwnd,&win);if(x<win.left||x+w>win.right||y<win.top||y+h>win.bottom)throw std::runtime_error("Region outside test window");
    const HMONITOR monitor=MonitorFromWindow(hwnd,MONITOR_DEFAULTTONULL);
    ComPtr<IDXGIFactory1> factory;check(CreateDXGIFactory1(IID_PPV_ARGS(&factory)),"factory");
    ComPtr<IDXGIAdapter1> adapter;ComPtr<IDXGIOutput1> output;DXGI_OUTPUT_DESC desc{};
    for(UINT a=0;!output;a++){
        if(factory->EnumAdapters1(a,adapter.ReleaseAndGetAddressOf())==DXGI_ERROR_NOT_FOUND)break;
        for(UINT o=0;;o++){ComPtr<IDXGIOutput> candidate;if(adapter->EnumOutputs(o,&candidate)==DXGI_ERROR_NOT_FOUND)break;
            check(candidate->GetDesc(&desc),"output desc");if(desc.Monitor==monitor){check(candidate.As(&output),"output1");break;}}
    }
    if(!output||desc.Rotation!=DXGI_MODE_ROTATION_IDENTITY)throw std::runtime_error("Requires an unrotated monitor displaying the test window");
    ComPtr<ID3D11Device> device;ComPtr<ID3D11DeviceContext> context;
    check(D3D11CreateDevice(adapter.Get(),D3D_DRIVER_TYPE_UNKNOWN,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,D3D11_SDK_VERSION,&device,nullptr,&context),"device");
    ComPtr<IDXGIOutputDuplication> dup;check(output->DuplicateOutput(device.Get(),&dup),"duplicate desktop");
    DXGI_OUTDUPL_DESC mode{};dup->GetDesc(&mode);
    const int left=x-desc.DesktopCoordinates.left,top=y-desc.DesktopCoordinates.top;
    if(left<0||top<0||left+w>(int)mode.ModeDesc.Width||top+h>(int)mode.ModeDesc.Height||win.left-18<desc.DesktopCoordinates.left)throw std::runtime_error("Test rectangle and outside trajectory must fit one monitor");
    D3D11_TEXTURE2D_DESC sd{};sd.Width=w;sd.Height=h;sd.MipLevels=sd.ArraySize=sd.SampleDesc.Count=1;sd.Format=DXGI_FORMAT_B8G8R8A8_UNORM;sd.Usage=D3D11_USAGE_STAGING;sd.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
    ComPtr<ID3D11Texture2D> stage;check(device->CreateTexture2D(&sd,nullptr,&stage),"staging texture");
    const D3D11_BOX crop{(UINT)left,(UINT)top,0,(UINT)(left+w),(UINT)(top+h),1};
    LARGE_INTEGER freq;QueryPerformanceFrequency(&freq);const auto origin=tick();
    const auto ms=[&](long long t){return (t-origin)*1000.0/freq.QuadPart;};
    // 0 warm; 1 continuous inside; 2 discrete steps inside; 3 outside warm;
    // 4 continuous outside; 5 discrete steps outside. Fixed cadence for A/B.
    const double duration=circle?11450.0:(physical?13000.0:7450.0);
    HWND receiver=WindowFromPoint({x+w/2,y-8});
    if(!receiver||GetAncestor(receiver,GA_ROOT)!=hwnd)throw std::runtime_error("Cannot locate the test window input surface");

    int interrupted=0;
    std::atomic<bool> stop{false};std::vector<Input> inputs;std::vector<Present> frames;
    inputs.reserve(circle?12000:3400);frames.reserve(3200);timeBeginPeriod(1);
    std::jthread pointer([&](std::stop_token token){
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);POINT old;GetPhysicalCursorPos(&old);int lastX=-999999,lastY=-999999;
        for(int i=0;!stop&&!token.stop_requested();i++){
            const double due=i*(1000.0/(circle?1000.0:240.0));if(due>=duration)break;
            while(ms(tick())+1.15<due&&!stop&&!token.stop_requested())Sleep(1);
            while(ms(tick())<due&&!stop&&!token.stop_requested())SwitchToThread();
            if(stop||token.stop_requested())break;
            POINT actual{};GetPhysicalCursorPos(&actual);
            if(GetForegroundWindow()!=hwnd){interrupted=1;stop=true;break;}
            if(physical && lastX!=-999999 && (std::abs(actual.x-lastX)>2 || std::abs(actual.y-lastY)>2)){interrupted=2;stop=true;break;}
            const double t=ms(tick());int px=0,py=0,phase=0;
            auto triangle=[](double u){u=std::fmod(std::max(0.,u),1.);return 1.-4.*std::fabs(u-0.5);};
            if(t<650){px=x+w/2-(int)(w*.43);py=y-8;}
            else if(circle && t<8650){
                phase=t<4650?1:6;
                const double theta=6.28318530718*3.5*((t-650)/1000.);
                const double radius=t<4650?w*.36:w*.92;
                px=(int)std::lround(x+w*.5+radius*std::cos(theta));
                py=(int)std::lround(y+h*.5+radius*std::sin(theta));
            }
            else if(circle){phase=2;px=(int)(x+w*.5+(int((t-8650)/350.)%2?1:-1)*w*.36);py=y-8;}
            else if(t<4650){phase=1;px=(int)std::lround(x+w*.5+w*.43*triangle((t-650)/1250.));py=y-8;}
            else if(t<7450){phase=2;px=(int)(x+w*.5+(int((t-4650)/350.)%2?1:-1)*w*.36);py=y-8;}
            else if(t<8000){phase=3;px=win.left-18;py=y+h/2-(int)(h*.48);}
            else if(t<11000){phase=4;px=win.left-18;py=(int)std::lround(y+h*.5+h*.48*triangle((t-8000)/1190.));}
            else{phase=5;px=win.left-18;py=(int)(y+h*.5+(int((t-11000)/400.)%2?1:-1)*h*.4);}
            if(px!=lastX||py!=lastY){const double at=ms(tick());if(physical){if(!SetPhysicalCursorPos(px,py)){interrupted=3;stop=true;break;}}
                else{POINT client{px,py};ScreenToClient(receiver,&client);if(!PostMessageW(receiver,WM_MOUSEMOVE,0,MAKELPARAM(client.x,client.y))){interrupted=4;stop=true;break;}}
                inputs.push_back({at,phase,px-x,py-y});lastX=px;lastY=py;}
        }
        if(physical && !stop && GetForegroundWindow()==hwnd) SetPhysicalCursorPos(old.x,old.y);
    });
    try{
        while(!stop&&ms(tick())<duration){
            if(GetForegroundWindow()!=hwnd || GetAncestor(WindowFromPoint({x+w/2,y+h/2}),GA_ROOT)!=hwnd)throw std::runtime_error("Test window lost foreground or crop was occluded");
            DXGI_OUTDUPL_FRAME_INFO fi{};ComPtr<IDXGIResource> resource;
            HRESULT hr=dup->AcquireNextFrame(20,&fi,&resource);if(hr==DXGI_ERROR_WAIT_TIMEOUT)continue;check(hr,"acquire frame");
            if(fi.LastPresentTime.QuadPart!=0){
                ComPtr<ID3D11Texture2D> tex;check(resource.As(&tex),"frame texture");
                context->CopySubresourceRegion(stage.Get(),0,0,0,0,tex.Get(),0,&crop);
                D3D11_MAPPED_SUBRESOURCE data{};check(context->Map(stage.Get(),0,D3D11_MAP_READ,0,&data),"map portrait");
                uint64_t hash=14695981039346656037ull;
                for(int v=4;v<h-4;v+=2){const auto* row=reinterpret_cast<const uint32_t*>(static_cast<const uint8_t*>(data.pData)+v*data.RowPitch);
                    for(int u=4;u<w-4;u+=2){hash^=row[u]&0xffffffu;hash*=1099511628211ull;}}
                context->Unmap(stage.Get(),0);frames.push_back({ms(fi.LastPresentTime.QuadPart),ms(tick()),hash,fi.AccumulatedFrames});
            }
            check(dup->ReleaseFrame(),"release frame");
        }
    }catch(...){stop=true;pointer.request_stop();pointer.join();timeEndPeriod(1);throw;}
    pointer.join();timeEndPeriod(1);if(stop)throw std::runtime_error("Input run interrupted (foreground/user pointer/OS error): "+std::to_string(interrupted));
    std::ofstream log(out);if(!log)throw std::runtime_error("Cannot create measurement output");
    log<<"type,time_ms,phase_or_sample_ms,x_or_hash,y_or_accumulated\n";log.precision(12);
    for(const auto& e:inputs)log<<"input,"<<e.time<<','<<e.phase<<','<<e.x<<','<<e.y<<'\n';
    for(const auto& e:frames)log<<"present,"<<e.present<<','<<e.sampled<<','<<e.hash<<','<<e.accumulated<<'\n';
    DEVMODEW current{};current.dmSize=sizeof(current);EnumDisplaySettingsW(desc.DeviceName,ENUM_CURRENT_SETTINGS,&current);
    printf("refresh_hz=%lu inputs=%zu compositor_samples=%zu portrait=%dx%d\n",current.dmDisplayFrequency,inputs.size(),frames.size(),w,h);return 0;
}
int wmain(int argc,wchar_t** argv){if(argc!=8)return 2;SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    try{return run(reinterpret_cast<HWND>(_wcstoui64(argv[1],nullptr,10)),_wtoi(argv[2]),_wtoi(argv[3]),_wtoi(argv[4]),_wtoi(argv[5]),argv[6],std::wstring(argv[7])==L"physical",std::wstring(argv[7])==L"circle");}
    catch(const std::exception& e){fprintf(stderr,"%s\n",e.what());return 1;}}
