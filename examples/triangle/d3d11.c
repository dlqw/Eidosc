// COM methods and addressable Win32 storage for examples/triangle/main.eidos.
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <d3d11.h>
#include <d3dcompiler.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

#pragma comment(lib, "d3d11")
#pragma comment(lib, "dxguid")
#pragma comment(lib, "user32")
#pragma comment(lib, "d3dcompiler")
_Static_assert(sizeof(void *) == 8, "Build for Windows x64");

static DXGI_SWAP_CHAIN_DESC desc;
static MSG msg;
static IDXGISwapChain *swap;
static ID3D11Device *device;
static ID3D11DeviceContext *ctx;
static ID3D11Texture2D *target;
static ID3D11RenderTargetView *view;
static ID3D11VertexShader *vs;
static ID3D11PixelShader *ps;
static ID3D11Buffer *buffer;
static ID3D11InputLayout *layout;
static float vertices[3][5];

uintptr_t tri_title(void)
{
    return (uintptr_t)L"Eidos   /   Direct3D 11";
}
uintptr_t tri_class(void)
{
    return (uintptr_t)L"STATIC";
}
uintptr_t tri_msg(void)
{
    return (uintptr_t)&msg;
}
uintptr_t tri_swap(void)
{
    return (uintptr_t)&swap;
}
uintptr_t tri_device(void)
{
    return (uintptr_t)&device;
}
uintptr_t tri_context(void)
{
    return (uintptr_t)&ctx;
}
uintptr_t tri_desc(uintptr_t window, UINT w, UINT h)
{
    desc.BufferDesc.Width = w;
    desc.BufferDesc.Height = h;
    desc.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 2;
    desc.OutputWindow = (HWND)window;
    desc.Windowed = TRUE;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    return (uintptr_t)&desc;
}

void tri_vertex(UINT i, float x, float y, float r, float g, float b)
{
    if (i < 3)
        memcpy(vertices[i], (float[]){x, y, r, g, b}, sizeof(vertices[i]));
}

static const char shader[] = "struct Vertex { float4 p : SV_POSITION; float3 rgb : COLOR; };"
                             "Vertex vertex(float2 p : POSITION, float3 rgb : COLOR) {"
                             "  Vertex v; v.p = float4(p,0,1); v.rgb = rgb; return v; }"
                             "float4 pixel(Vertex v) : SV_TARGET { return float4(v.rgb,1); }";

#define TRY(call)                                                                                                      \
    do                                                                                                                 \
    {                                                                                                                  \
        if (FAILED(hr = (call)))                                                                                       \
            goto cleanup;                                                                                              \
    } while (0)
#define DROP(p)                                                                                                        \
    do                                                                                                                 \
    {                                                                                                                  \
        if (p)                                                                                                         \
        {                                                                                                              \
            IUnknown_Release((IUnknown *)(p));                                                                         \
            (p) = NULL;                                                                                                \
        }                                                                                                              \
    } while (0)
HRESULT tri_pipeline(void)
{
    HRESULT hr;
    ID3DBlob *v = NULL, *p = NULL;
    D3D11_INPUT_ELEMENT_DESC elements[] = {
        {"POSITION", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 0, D3D11_INPUT_PER_VERTEX_DATA, 0},
        {"COLOR", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 8, D3D11_INPUT_PER_VERTEX_DATA, 0},
    };
    D3D11_BUFFER_DESC bd = {
        .ByteWidth = sizeof vertices, .Usage = D3D11_USAGE_IMMUTABLE, .BindFlags = D3D11_BIND_VERTEX_BUFFER};
    D3D11_SUBRESOURCE_DATA data = {.pSysMem = vertices};
    D3D11_VIEWPORT viewport = {0, 0, (float)desc.BufferDesc.Width, (float)desc.BufferDesc.Height, 0, 1};
    UINT stride = sizeof vertices[0], offset = 0;
    TRY(IDXGISwapChain_GetBuffer(swap, 0, &IID_ID3D11Texture2D, (void **)&target));
    TRY(ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)target, NULL, &view));
    TRY(D3DCompile(shader, sizeof shader - 1, NULL, NULL, NULL, "vertex", "vs_4_0", 0, 0, &v, NULL));
    TRY(D3DCompile(shader, sizeof shader - 1, NULL, NULL, NULL, "pixel", "ps_4_0", 0, 0, &p, NULL));
    TRY(ID3D11Device_CreateVertexShader(device, ID3D10Blob_GetBufferPointer(v), ID3D10Blob_GetBufferSize(v), NULL,
                                        &vs));
    TRY(ID3D11Device_CreatePixelShader(device, ID3D10Blob_GetBufferPointer(p), ID3D10Blob_GetBufferSize(p), NULL, &ps));
    TRY(ID3D11Device_CreateInputLayout(device, elements, 2, ID3D10Blob_GetBufferPointer(v), ID3D10Blob_GetBufferSize(v),
                                       &layout));
    TRY(ID3D11Device_CreateBuffer(device, &bd, &data, &buffer));
    ID3D11DeviceContext_IASetInputLayout(ctx, layout);
    ID3D11DeviceContext_IASetVertexBuffers(ctx, 0, 1, &buffer, &stride, &offset);
    ID3D11DeviceContext_IASetPrimitiveTopology(ctx, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ID3D11DeviceContext_VSSetShader(ctx, vs, NULL, 0);
    ID3D11DeviceContext_PSSetShader(ctx, ps, NULL, 0);
    ID3D11DeviceContext_RSSetViewports(ctx, 1, &viewport);
cleanup:
    DROP(v);
    DROP(p);
    return hr;
}

void tri_clear(float r, float g, float b)
{
    ID3D11DeviceContext_OMSetRenderTargets(ctx, 1, &view, NULL);
    const float rgba[] = {r, g, b, 1};
    ID3D11DeviceContext_ClearRenderTargetView(ctx, view, rgba);
}
void tri_draw(UINT count)
{
    ID3D11DeviceContext_Draw(ctx, count, 0);
}
HRESULT tri_present(UINT interval)
{
    return IDXGISwapChain_Present(swap, interval, 0);
}

// Read back the actual swap chain buffer before Present discards it.
HRESULT tri_capture(void)
{
    HRESULT hr;
    D3D11_TEXTURE2D_DESC d;
    ID3D11Texture2D *copy = NULL;
    D3D11_MAPPED_SUBRESOURCE m;
    ID3D11Texture2D_GetDesc(target, &d);
    d.Usage = D3D11_USAGE_STAGING;
    d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    d.BindFlags = d.MiscFlags = 0;
    TRY(ID3D11Device_CreateTexture2D(device, &d, NULL, &copy));
    ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)copy, (ID3D11Resource *)target);
    TRY(ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)copy, 0, D3D11_MAP_READ, 0, &m));
    FILE *out = NULL;
    if (fopen_s(&out, "triangle.ppm", "wbx") != 0)
        hr = HRESULT_FROM_WIN32(ERROR_OPEN_FAILED);
    else
    {
        fprintf(out, "P6\n%u %u\n255\n", d.Width, d.Height);
        for (UINT y = 0; y < d.Height; y++)
        {
            const uint8_t *row = (const uint8_t *)m.pData + y * m.RowPitch;
            for (UINT x = 0; x < d.Width; x++)
                fwrite(row + x * 4, 1, 3, out);
        }
        if (ferror(out))
            hr = E_FAIL;
        if (fclose(out))
            hr = E_FAIL;
    }
    ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)copy, 0);
cleanup:
    DROP(copy);
    return hr;
}

void tri_release(void)
{
    if (ctx)
        ID3D11DeviceContext_ClearState(ctx);
    DROP(layout);
    DROP(buffer);
    DROP(ps);
    DROP(vs);
    DROP(view);
    DROP(target);
    DROP(swap);
    DROP(ctx);
    DROP(device);
}
