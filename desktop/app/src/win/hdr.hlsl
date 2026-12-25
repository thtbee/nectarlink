// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
Texture2D<float4> frame : register(t0);
cbuffer Display : register(b0) { float whiteScale; };

float4 vertex(uint id : SV_VertexID) : SV_Position {
    // One oversized triangle covers the viewport without a vertex buffer.
    return float4(id == 1 ? 3 : -1, id == 2 ? -3 : 1, 0, 1);
}

float4 pixel(float4 position : SV_Position) : SV_Target {
    float4 sampleColor = frame.Load(int3(position.xy, 0));
    float3 rgb = max(sampleColor.rgb * whiteScale, 0);
    float peak = max(rgb.r, max(rgb.g, rgb.b));
    // Roll the brightest fifth into the remaining headroom, preserving hue.
    if (peak > 0.8) {
        float excess = peak - 0.8;
        rgb *= (0.8 + 0.2 * excess / (0.2 + excess)) / peak;
    }
    float3 encoded = rgb <= 0.0031308 ? 12.92 * rgb : 1.055 * pow(rgb, 1.0 / 2.4) - 0.055;
    return float4(encoded, sampleColor.a);
}
