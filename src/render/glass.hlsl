// Liquid glass in one pass: refraction, blur, tint, rim light and shadow all come from one signed distance field.
cbuffer C : register(b0) {
    float4 pill;  // centre.xy, half size.xy (window px)
    float4 bg;    // backdrop origin.xy (window px), size.xy
    float4 opt;   // corner radius, dpi scale, has backdrop, blur factor
    float4 tint;  // rgb, amount
    float4 cur;   // cursor.xy, glow amount, 1 = colours as they are
    float4 parts[4]; // for `genie` only
};
Texture2D tex : register(t0);
SamplerState smp : register(s0);

float4 vs(uint i : SV_VertexID) : SV_Position {
    float2 u = float2((i << 1) & 2, i & 2);
    return float4(u * float2(2, -2) + float2(-1, 1), 0, 1);
}

float sd(float2 q) {
    q = abs(q) - pill.zw + opt.x;
    return length(max(q, 0)) + min(max(q.x, q.y), 0) - opt.x;
}

// 12 golden-angle taps on a mip level: the mip chain does the wide part of the blur for free.
float3 blur(float2 px, float radius, float lod) {
    float3 c = 0;
    for (int i = 0; i < 12; i++) {
        float2 o;
        sincos(i * 2.39996, o.y, o.x);
        c += tex.SampleLevel(smp, (px + o * radius * sqrt((i + 0.5) / 12) - bg.xy) / bg.zw, lod).rgb;
    }
    return c / 12;
}

float4 ps(float4 pos : SV_Position) : SV_Target {
    float s = opt.y;
    float2 q = pos.xy - pill.xy;
    float d = sd(q);
    if (d > 20 * s) return 0;

    float shadow = 0.22 * exp(-max(sd(q - float2(0, 2 * s)), 0) / (5 * s)) * saturate((20 * s - d) / (8 * s));
    float cover = saturate(0.5 - d);
    if (cover <= 0) return float4(0, 0, 0, shadow);

    float2 n = float2(sd(q + float2(1, 0)) - sd(q - float2(1, 0)), sd(q + float2(0, 1)) - sd(q - float2(0, 1)));
    n /= max(length(n), 1e-4);
    float t = saturate(1 + d / (15 * s));          // 0 on the flat centre, 1 at the edge
    float bend = 1 - sqrt(max(1 - t * t, 0));      // slope of a convex round bevel

    float3 c = tint.rgb;
    if (opt.z > 0) {
        float2 off = -n * bend * 30 * s;
        float radius = lerp(7 * opt.w * opt.w, 1.5, t) * s, lod = lerp(2.5 * opt.w, 0.8, t) + max(log2(s / 1.5), 0) - 1; // coarser on dense screens, or the taps show; the picture is half size
        c = blur(pos.xy + off, radius, lod);
        if (t > 0.35) {                            // dispersion, only where the glass really bends
            c.r = blur(pos.xy + off * 1.10, radius, lod).r;
            c.b = blur(pos.xy + off * 0.90, radius, lod).b;
        }
        float l = dot(c, float3(0.2126, 0.7152, 0.0722));
        c = saturate(lerp(l.xxx, c, lerp(1.35, 1, cur.w)));
        c = lerp(c, tint.rgb, tint.a * (1 - 0.55 * bend));
    }

    float facing = pow(abs(dot(n, normalize(float2(-0.55, -0.83)))), 3);
    float rim = smoothstep(-1.8 * s, -0.3 * s, d);
    c += rim * (0.10 + 0.55 * facing) + pow(t, 4) * 0.07;
    float2 g = (pos.xy - cur.xy) / (46 * s);
    c += cur.z * exp(-dot(g, g)) * (0.10 + 0.25 * rim);

    return float4(saturate(c) * cover, cover + shadow * (1 - cover));
}

// A window's picture pulled into its icon: pill = the open window and bg = the icon, both left, top, right, bottom;
// opt = how far its top edge, its bottom edge and the bend are, 0..1, and the row above which nothing is drawn;
// tint.x = the row down to which the strip below it flies along (0: there is none);
// parts = the colours of that from left to right, w = where each ends, as a share of the width;
// cur.x = how far the picture has faded, 0..1. The strip does not.
SamplerState fine : register(s1);

float4 genie(float4 pos : SV_Position) : SV_Target {
    float goal = (bg.y + bg.w) / 2;                // the picture ends in the middle of the icon
    float top = lerp(pill.y, goal, opt.x), bottom = lerp(pill.w, goal, opt.y);
    float end = max(bottom, lerp(tint.x, goal, opt.y));
    float narrow = opt.z * smoothstep(pill.y, max(goal, pill.y + 1), pos.y);
    float l = lerp(pill.x, bg.x, narrow), r = lerp(pill.z, bg.z, narrow);
    float a = pos.x - l, b = r - pos.x;
    float cover = saturate(a / fwidth(a) + 0.5) * saturate(b / fwidth(b) + 0.5) * saturate(pos.y - top + 0.5) * saturate(end - pos.y + 0.5) * saturate(pos.y - opt.w + 0.5);
    float2 at = float2(a / (r - l), (pos.y - top) / max(bottom - top, 0.01));
    float3 c = tex.Sample(fine, at).rgb;
    if (tint.x > 0 && pos.y > bottom) c = (at.x < parts[0].w ? parts[0] : at.x < parts[1].w ? parts[1] : at.x < parts[2].w ? parts[2] : parts[3]).rgb;
    else cover *= 1 - cur.x;
    return float4(c, 1) * cover;
}
