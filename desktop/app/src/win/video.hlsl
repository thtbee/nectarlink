// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// Decoded video (brightness and color planes) as what a normal screen shows.
// The same sums as desktop/logic/src/video_colors.rs; a test holds it to them.
Texture2D<float> lumaPlane : register(t0);
Texture2D<float2> chromaPlane : register(t1);
SamplerState between : register(s0);
cbuffer Look : register(b0) {
    float2 extent;  // the part of the planes with the picture in it
    float codes;    // a sample of 1 as a 10-bit number
    float curve;    // 0 SDR, 1 HLG, 2 PQ
    float4 weights; // red from cr, green from cb and cr, blue from cb
    float4 range;   // black, brightness and color scale
};

struct Corner {
    float4 position : SV_Position;
    float2 at : TEXCOORD0;
};

Corner vertex(uint id : SV_VertexID) {
    // One oversized triangle covers the picture.
    float2 at = float2(id == 1 ? 2 : 0, id == 2 ? 2 : 0);
    Corner corner;
    corner.position = float4(at.x * 2 - 1, 1 - at.y * 2, 0, 1);
    corner.at = at * extent;
    return corner;
}

float3 hlgNits(float3 e) {
    float3 low = e * e / 3;
    float3 high = (exp((e - 0.5599107) / 0.17883277) + 0.28466892) / 12;
    float3 light = e <= 0.5 ? low : high;
    return light * 1000 * pow(max(dot(light, float3(0.2627, 0.6780, 0.0593)), 0), 0.2);
}

float3 pqNits(float3 e) {
    float3 p = pow(max(e, 0), 1 / 78.84375);
    return 10000 * pow(max(p - 0.8359375, 0) / (18.8515625 - 18.6875 * p), 1 / 0.1593017578125);
}

float4 pixel(Corner corner) : SV_Target {
    float y = (lumaPlane.Sample(between, corner.at) * codes - range.x) * range.y;
    float2 c = (chromaPlane.Sample(between, corner.at) * codes - 512) * range.z;
    float3 rgb = saturate(float3(y + weights.x * c.y, y - weights.y * c.x - weights.z * c.y, y + weights.w * c.x));
    if (curve > 0.5) {
        float3 light = (curve < 1.5 ? hlgNits(rgb) : pqNits(rgb)) / 203;
        rgb = max(float3(dot(light, float3(1.6605, -0.5876, -0.0728)), dot(light, float3(-0.1246, 1.1329, -0.0083)),
                         dot(light, float3(-0.0182, -0.1006, 1.1187))), 0);
        float peak = max(rgb.r, max(rgb.g, rgb.b));
        if (peak > 0.8) {
            float excess = peak - 0.8;
            rgb *= (0.8 + 0.2 * excess / (0.2 + excess)) / peak;
        }
        rgb = rgb <= 0.0031308 ? 12.92 * rgb : 1.055 * pow(rgb, 1 / 2.4) - 0.055;
    }
    return float4(rgb, 1);
}
