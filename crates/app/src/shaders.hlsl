struct Tile {
    float4 c01;   // screen position of the corners 0 (left top) and 1 (right top)
    float4 c23;   // corners 2 (left bottom) and 3 (right bottom)
    float4 uv;    // texture rectangle in texels
    uint array, slice;
    float fade;
    float ratio;  // texels per screen pixel
};
StructuredBuffer<Tile> tiles : register(t0);
Texture2DArray<float4> tex[16] : register(t1);
Texture3D<float4> lut : register(t17);
Texture2D<float4> flat_tex : register(t18);
SamplerState lin : register(s0);
SamplerState mip : register(s1);
cbuffer Frame : register(b0) {
    float2 view;      // size in pixels
    uint flags;       // 1 = has transparency, 2 = colour table
    uint first;       // first tile of this draw call
    float4 back0;     // what is behind transparent pixels, two colours for the checkerboard
    float4 back1;
};
struct V { float4 pos : SV_Position; float2 t : T; nointerpolation uint id : I; };

// entry vs_5_0
V vs_tile(uint v : SV_VertexID, uint i : SV_InstanceID) {
    Tile t = tiles[i + first];
    V o;
    float2 p = v == 0 ? t.c01.xy : v == 1 ? t.c01.zw : v == 2 ? t.c23.xy : t.c23.zw;
    o.pos = float4(p.x / view.x * 2 - 1, 1 - p.y / view.y * 2, 0, 1);
    o.t = float2(v & 1 ? t.uv.z : t.uv.x, v & 2 ? t.uv.w : t.uv.y);
    o.id = i + first;
    return o;
}

static const float TEX = 514;
float4 take(uint a, float2 t, uint s) {
    float3 p = float3(t / TEX, s);
    [branch] switch (a) {
        case 0: return tex[0].SampleLevel(lin, p, 0);
        case 1: return tex[1].SampleLevel(lin, p, 0);
        case 2: return tex[2].SampleLevel(lin, p, 0);
        case 3: return tex[3].SampleLevel(lin, p, 0);
        case 4: return tex[4].SampleLevel(lin, p, 0);
        case 5: return tex[5].SampleLevel(lin, p, 0);
        case 6: return tex[6].SampleLevel(lin, p, 0);
        case 7: return tex[7].SampleLevel(lin, p, 0);
        case 8: return tex[8].SampleLevel(lin, p, 0);
        case 9: return tex[9].SampleLevel(lin, p, 0);
        case 10: return tex[10].SampleLevel(lin, p, 0);
        case 11: return tex[11].SampleLevel(lin, p, 0);
        case 12: return tex[12].SampleLevel(lin, p, 0);
        case 13: return tex[13].SampleLevel(lin, p, 0);
        case 14: return tex[14].SampleLevel(lin, p, 0);
        default: return tex[15].SampleLevel(lin, p, 0);
    }
}
// Smoothing with transparency: colours count as much as they are visible.
float4 take_alpha(uint a, float2 t, uint s) {
    float2 b = floor(t - 0.5) + 0.5, f = t - b;
    float4 c = 0;
    for (int y = 0; y < 2; y++) for (int x = 0; x < 2; x++) {
        float4 k = take(a, b + float2(x, y), s);
        k.rgb *= k.a;
        c += k * (x ? f.x : 1 - f.x) * (y ? f.y : 1 - f.y);
    }
    return c;
}
float3 encode(float3 c) { c = saturate(c); return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(abs(c), 1 / 2.4) - 0.055; }

float4 get(uint a, float2 t, uint s) {
    float4 c;
    [branch] if ((flags & 1) || (a & 256)) c = take_alpha(a & 255, t, s); else c = take(a, t, s);
    return c;
}

// Colour profile, then the background behind transparent parts. `c` is linear and, with `a`, premultiplied.
float4 finish(float4 c, bool a, float2 pos, float fade) {
    float3 rgb = encode(a ? (c.a > 0 ? c.rgb / c.a : 0) : c.rgb);
    if (flags & 2) rgb = lut.SampleLevel(lin, rgb * (32.0 / 33) + 0.5 / 33, 0).rgb;
    if (a) {
        float2 q = floor(pos / 8);
        float3 back = fmod(q.x + q.y, 2) > 0.5 ? back1.rgb : back0.rgb;
        rgb = rgb * c.a + back * (1 - c.a);
    }
    return float4(rgb, fade);
}

// Moving pictures: one texture with mip levels.
// entry ps_5_0
float4 ps_flat(V i) : SV_Target {
    Tile t = tiles[i.id];
    float4 c = flat_tex.Sample(mip, i.t);
    if (flags & 1) c.rgb *= c.a;
    return finish(c, (flags & 1) != 0, i.pos.xy, t.fade);
}

// entry ps_5_0
float4 ps_tile(V i) : SV_Target {
    Tile t = tiles[i.id];
    float2 p = i.t;
    float4 c;
    if (t.ratio < 0.25) {
        // above 400%: square pixels with a soft edge of one screen pixel
        float2 b = floor(p), f = p - b;
        p = b + 0.5 + sign(f - 0.5) * saturate((abs(f - 0.5) - 0.5) / t.ratio + 0.5) ;
        c = get(t.array, p, t.slice);
    } else if (t.ratio <= 1.0001) {
        c = get(t.array, p, t.slice);
    } else {
        // shrinking: average the covered area, in linear light because the textures decode sRGB
        float o = min((t.ratio - 1) * 0.5, 1);
        c = (get(t.array, p + float2(-o, -o), t.slice) + get(t.array, p + float2(o, -o), t.slice)
           + get(t.array, p + float2(-o, o), t.slice) + get(t.array, p + float2(o, o), t.slice)) * 0.25;
    }
    // Half a tile, while the rest is still being read: what lies below is seen through the empty part.
    if ((t.array & 256) && !(flags & 1)) { float k = c.a; return finish(float4(k > 0 ? c.rgb / k : 0, 1), false, i.pos.xy, t.fade * k); }
    return finish(c, (flags & 1) != 0, i.pos.xy, t.fade);
}
