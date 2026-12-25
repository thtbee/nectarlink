// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// The DirectShow graph and allocator run in the camera client's process.
// Timing uses Win32 rather than std::thread or std::chrono, so the filter
// doesn't pull msvcp140.dll into an app that may ship its own copy.
#include <streams.h>
#include <memory>
#include <new>

// Required by the DirectShow Base Classes' optional filter registration
// helpers. NectarLink supplies its own COM entry points and registration.
HINSTANCE g_hInst = nullptr;
int g_cTemplates = 0;
CFactoryTemplate g_Templates[1]{};

namespace {
using Reader = std::unique_ptr<void, void (*)(void*)>;
using ReadFrame = void (*)(void*, unsigned char*, int, int);

constexpr wchar_t CameraName[] = L"NectarLink Webcam";
constexpr REFERENCE_TIME FrameDuration = 333333;

// The performance counter's ticks per second; fixed at boot.
LONGLONG counter_frequency()
{
    static const LONGLONG frequency = [] {
        LARGE_INTEGER value{};
        QueryPerformanceFrequency(&value);
        return value.QuadPart;
    }();
    return frequency;
}

LONGLONG counter_now()
{
    LARGE_INTEGER value{};
    QueryPerformanceCounter(&value);
    return value.QuadPart;
}

// Sleeps until the counter reaches `deadline`, to the nearest millisecond.
void sleep_until(LONGLONG deadline)
{
    const LONGLONG remaining = deadline - counter_now();
    if (remaining > 0)
        Sleep(static_cast<DWORD>(remaining * 1000 / counter_frequency()));
}

struct Mode {
    LONG width;
    LONG height;

    LONG bytes() const { return width * height * 3; }
};

// The phone can send other aspect ratios. The existing shared-memory reader
// fits those frames to whichever capture mode the client selects.
constexpr Mode Modes[] = {{1280, 720}, {1920, 1080}};
constexpr int ModeCount = ARRAYSIZE(Modes);

HRESULT media_type(int index, CMediaType& media)
{
    const auto& mode = Modes[index];
    auto* video = reinterpret_cast<VIDEOINFOHEADER*>(media.AllocFormatBuffer(sizeof(VIDEOINFOHEADER)));
    if (!video)
        return E_OUTOFMEMORY;
    *video = {};
    video->AvgTimePerFrame = FrameDuration;
    video->dwBitRate = mode.bytes() * 8 * 30;
    video->bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    video->bmiHeader.biWidth = mode.width;
    video->bmiHeader.biHeight = mode.height; // positive means bottom-up RGB
    video->bmiHeader.biPlanes = 1;
    video->bmiHeader.biBitCount = 24;
    video->bmiHeader.biCompression = BI_RGB;
    video->bmiHeader.biSizeImage = mode.bytes();
    media.SetType(&MEDIATYPE_Video);
    media.SetSubtype(&MEDIASUBTYPE_RGB24);
    media.SetFormatType(&FORMAT_VideoInfo);
    media.SetTemporalCompression(FALSE);
    media.SetSampleSize(mode.bytes());
    return S_OK;
}

int mode_index(const AM_MEDIA_TYPE& media)
{
    if (media.majortype != MEDIATYPE_Video || media.subtype != MEDIASUBTYPE_RGB24 ||
        media.formattype != FORMAT_VideoInfo || !media.pbFormat ||
        media.cbFormat < sizeof(VIDEOINFOHEADER))
        return -1;
    const auto& video = *reinterpret_cast<const VIDEOINFOHEADER*>(media.pbFormat);
    const auto& bitmap = video.bmiHeader;
    // The pin sends 30 frames a second, stamped as such, whatever rate the
    // client asks for. Chromium-based apps ask for the page's rate when it's
    // lower (24 fps is 416666), and can't open the camera when that's refused.
    if (bitmap.biSize != sizeof(BITMAPINFOHEADER) || bitmap.biPlanes != 1 ||
        bitmap.biBitCount != 24 || bitmap.biCompression != BI_RGB || video.AvgTimePerFrame < 0)
        return -1;
    for (int i = 0; i < ModeCount; ++i) {
        if (bitmap.biWidth == Modes[i].width && bitmap.biHeight == Modes[i].height &&
            (bitmap.biSizeImage == 0 || bitmap.biSizeImage == static_cast<DWORD>(Modes[i].bytes())))
            return i;
    }
    return -1;
}

class CapturePin final : public CSourceStream, public IAMStreamConfig, public IKsPropertySet {
public:
    CapturePin(HRESULT* result, CSource* source, Reader reader, ReadFrame read)
        : CSourceStream(L"NectarLink Capture", result, source, L"Capture"),
          reader_(std::move(reader)), read_(read) {}

    DECLARE_IUNKNOWN;
    STDMETHODIMP NonDelegatingQueryInterface(REFIID iid, void** object) override
    {
        if (iid == IID_IAMStreamConfig)
            return GetInterface(static_cast<IAMStreamConfig*>(this), object);
        if (iid == IID_IKsPropertySet)
            return GetInterface(static_cast<IKsPropertySet*>(this), object);
        return CSourceStream::NonDelegatingQueryInterface(iid, object);
    }

    HRESULT GetMediaType(int position, CMediaType* media) override
    {
        if (position < 0)
            return E_INVALIDARG;
        if (preferred_ >= 0)
            return position == 0 ? media_type(preferred_, *media) : VFW_S_NO_MORE_ITEMS;
        return position < ModeCount ? media_type(position, *media) : VFW_S_NO_MORE_ITEMS;
    }

    HRESULT CheckMediaType(const CMediaType* media) override
    {
        const int index = mode_index(*media);
        return index >= 0 && (preferred_ < 0 || index == preferred_) ? S_OK : VFW_E_TYPE_NOT_ACCEPTED;
    }

    HRESULT DecideBufferSize(IMemAllocator* allocator, ALLOCATOR_PROPERTIES* request) override
    {
        const int index = mode_index(m_mt);
        if (index < 0)
            return VFW_E_TYPE_NOT_ACCEPTED;
        request->cbBuffer = max(request->cbBuffer, Modes[index].bytes());
        request->cBuffers = max(request->cBuffers, 2L);
        request->cbAlign = max(request->cbAlign, 1L);
        ALLOCATOR_PROPERTIES actual{};
        const HRESULT result = allocator->SetProperties(request, &actual);
        if (FAILED(result))
            return result;
        return actual.cbBuffer >= request->cbBuffer && actual.cBuffers >= request->cBuffers
            ? S_OK : E_FAIL;
    }

    HRESULT OnThreadStartPlay() override
    {
        sample_time_ = 0;
        next_frame_ = counter_now();
        return DeliverNewSegment(0, MAXLONGLONG, 1.0);
    }

    HRESULT FillBuffer(IMediaSample* sample) override
    {
        const int index = mode_index(m_mt);
        if (index < 0 || sample->GetSize() < Modes[index].bytes())
            return E_FAIL;
        const auto& mode = Modes[index];
        BYTE* output = nullptr;
        HRESULT result = sample->GetPointer(&output);
        if (FAILED(result))
            return result;

        sleep_until(next_frame_);
        const LONGLONG now = counter_now();
        const LONGLONG interval = FrameDuration * counter_frequency() / 10000000;
        const LONGLONG scheduled = next_frame_ + interval;
        next_frame_ = scheduled > now ? scheduled : now + interval;
        read_(reader_.get(), output, mode.width, mode.height);

        REFERENCE_TIME end = sample_time_ + FrameDuration;
        if (FAILED(result = sample->SetTime(&sample_time_, &end)))
            return result;
        if (FAILED(result = sample->SetActualDataLength(mode.bytes())))
            return result;
        if (FAILED(result = sample->SetDiscontinuity(sample_time_ == 0)))
            return result;
        sample_time_ = end;
        return sample->SetSyncPoint(TRUE);
    }

    STDMETHODIMP SetFormat(AM_MEDIA_TYPE* media) override
    {
        CAutoLock lock(m_pFilter->pStateLock());
        if (!IsStopped())
            return VFW_E_NOT_STOPPED;
        const int index = media ? mode_index(*media) : -1;
        if (media && index < 0)
            return VFW_E_INVALIDMEDIATYPE;
        if (IsConnected() && index >= 0 && index != mode_index(m_mt))
            return VFW_E_ALREADY_CONNECTED;
        preferred_ = index;
        return S_OK;
    }

    STDMETHODIMP GetFormat(AM_MEDIA_TYPE** media) override
    {
        if (!media)
            return E_POINTER;
        *media = nullptr;
        CAutoLock lock(m_pFilter->pStateLock());
        if (IsConnected()) {
            *media = CreateMediaType(&m_mt);
        } else {
            CMediaType current;
            const HRESULT result = media_type(preferred_ < 0 ? 0 : preferred_, current);
            if (FAILED(result))
                return result;
            *media = CreateMediaType(&current);
        }
        return *media ? S_OK : E_OUTOFMEMORY;
    }

    STDMETHODIMP GetNumberOfCapabilities(int* count, int* size) override
    {
        if (!count || !size)
            return E_POINTER;
        *count = ModeCount;
        *size = sizeof(VIDEO_STREAM_CONFIG_CAPS);
        return S_OK;
    }

    STDMETHODIMP GetStreamCaps(int index, AM_MEDIA_TYPE** media, BYTE* bytes) override
    {
        if (!media || !bytes)
            return E_POINTER;
        *media = nullptr;
        if (index < 0)
            return E_INVALIDARG;
        if (index >= ModeCount)
            return S_FALSE;
        CMediaType type;
        const HRESULT result = media_type(index, type);
        if (FAILED(result))
            return result;
        *media = CreateMediaType(&type);
        if (!*media)
            return E_OUTOFMEMORY;
        const auto& mode = Modes[index];
        VIDEO_STREAM_CONFIG_CAPS caps{};
        caps.guid = FORMAT_VideoInfo;
        caps.InputSize = {mode.width, mode.height};
        caps.MinCroppingSize = caps.MaxCroppingSize = caps.InputSize;
        caps.MinOutputSize = caps.MaxOutputSize = caps.InputSize;
        caps.MinFrameInterval = caps.MaxFrameInterval = FrameDuration;
        caps.MinBitsPerSecond = caps.MaxBitsPerSecond = mode.bytes() * 8 * 30;
        CopyMemory(bytes, &caps, sizeof(caps));
        return S_OK;
    }

    STDMETHODIMP Set(REFGUID, DWORD, LPVOID, DWORD, LPVOID, DWORD) override { return E_NOTIMPL; }

    STDMETHODIMP Get(REFGUID set, DWORD id, LPVOID, DWORD, LPVOID data, DWORD size, DWORD* returned)
        override
    {
        DWORD support;
        const HRESULT result = QuerySupported(set, id, &support);
        if (FAILED(result))
            return result;
        if (returned)
            *returned = sizeof(GUID);
        if (!data)
            return returned ? S_OK : E_POINTER;
        if (size < sizeof(GUID))
            return HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER);
        CopyMemory(data, &PIN_CATEGORY_CAPTURE, sizeof(GUID));
        return S_OK;
    }

    STDMETHODIMP QuerySupported(REFGUID set, DWORD id, DWORD* support) override
    {
        if (set != AMPROPSETID_Pin)
            return E_PROP_SET_UNSUPPORTED;
        if (id != AMPROPERTY_PIN_CATEGORY)
            return E_PROP_ID_UNSUPPORTED;
        if (!support)
            return E_POINTER;
        *support = KSPROPERTY_SUPPORT_GET;
        return S_OK;
    }

private:
    int preferred_ = -1;
    Reader reader_;
    ReadFrame read_;
    REFERENCE_TIME sample_time_ = 0;
    LONGLONG next_frame_ = 0;
};
} // namespace

namespace {
HRESULT create_filter(const GUID* clsid, void* context, void (*destroy)(void*), ReadFrame read, void** filter)
{
    Reader reader(context, destroy);
    auto source = std::unique_ptr<CSource>(new (std::nothrow) CSource(CameraName, nullptr, *clsid));
    if (!source)
        return E_OUTOFMEMORY;
    HRESULT result = S_OK;
    auto* pin = new (std::nothrow) CapturePin(&result, source.get(), std::move(reader), read);
    if (!pin)
        return E_OUTOFMEMORY;
    if (FAILED(result)) {
        delete pin;
        return result;
    }
    result = source->NonDelegatingQueryInterface(IID_IBaseFilter, filter);
    if (SUCCEEDED(result))
        source.release(); // the caller owns the COM reference
    return result;
}
} // namespace

// The base classes allocate with a throwing new (adding the pin, for one), and
// a C++ exception must not unwind into the Rust or COM code that called in.
extern "C" HRESULT nectarlink_directshow_create(
    const GUID* clsid, void* context, void (*destroy)(void*), ReadFrame read, void** filter)
{
    try {
        return create_filter(clsid, context, destroy, read, filter);
    } catch (const std::bad_alloc&) {
        return E_OUTOFMEMORY;
    } catch (...) {
        return E_UNEXPECTED;
    }
}

extern "C" bool nectarlink_directshow_busy()
{
    return CBaseObject::ObjectsActive() != 0;
}

extern "C" HRESULT nectarlink_directshow_register(const GUID* clsid, bool install)
{
    const HRESULT init = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(init) && init != RPC_E_CHANGED_MODE)
        return init;

    IFilterMapper2* mapper = nullptr;
    HRESULT result = CoCreateInstance(CLSID_FilterMapper2, nullptr, CLSCTX_INPROC_SERVER,
                                     IID_IFilterMapper2, reinterpret_cast<void**>(&mapper));
    if (SUCCEEDED(result)) {
        if (install) {
            const REGPINTYPES media{&MEDIATYPE_Video, &MEDIASUBTYPE_RGB24};
            const REGFILTERPINS2 pin{REG_PINFLAG_B_OUTPUT, 1, 1, &media, 0, nullptr, &PIN_CATEGORY_CAPTURE};
            REGFILTER2 filter{};
            filter.dwVersion = 2;
            filter.dwMerit = MERIT_DO_NOT_USE;
            filter.cPins2 = 1;
            filter.rgPins2 = &pin;
            result = mapper->RegisterFilter(*clsid, CameraName, nullptr, &CLSID_VideoInputDeviceCategory,
                                            nullptr, &filter);
        } else {
            result = mapper->UnregisterFilter(&CLSID_VideoInputDeviceCategory, nullptr, *clsid);
        }
        mapper->Release();
    }
    if (SUCCEEDED(init))
        CoUninitialize();
    return result;
}
