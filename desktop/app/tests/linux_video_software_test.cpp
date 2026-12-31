// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "../cpp/linux_video_codec.cpp"
#include <cassert>
#include <cstdlib>
#include <cstring>
#include <fstream>

static void write_line(const std::filesystem::path& path, const char* value)
{
    std::filesystem::create_directories(path.parent_path());
    std::ofstream(path) << value << '\n';
}

static void sleeping_gpus_go_last()
{
    char pattern[] = "/tmp/nectarlink-sysfs-XXXXXX";
    const char* dir = mkdtemp(pattern);
    assert(dir);
    const std::filesystem::path sys = dir;
    assert(!nvidia_asleep(sys));
    const auto gpu = sys / "bus" / "pci" / "devices" / "0000:01:00.0";
    const auto audio = sys / "bus" / "pci" / "devices" / "0000:01:00.1";
    const auto intel = sys / "bus" / "pci" / "devices" / "0000:00:02.0";
    write_line(gpu / "vendor", "0x10de");
    write_line(gpu / "class", "0x030200");
    write_line(gpu / "power" / "runtime_status", "suspended");
    write_line(audio / "vendor", "0x10de");
    write_line(audio / "class", "0x040300");
    write_line(audio / "power" / "runtime_status", "active");
    write_line(intel / "vendor", "0x8086");
    write_line(intel / "class", "0x030000");
    write_line(intel / "power" / "runtime_status", "active");
    assert(nvidia_asleep(sys));
    const auto cuda = hardware_devices(AV_HWDEVICE_TYPE_CUDA, sys);
    assert(cuda.size() == 1 && cuda[0].asleep && cuda[0].deferred);
    write_line(gpu / "power" / "runtime_status", "active");
    assert(!nvidia_asleep(sys));
    write_line(sys / "class" / "drm" / "renderD129" / "device" / "power" / "runtime_status", "suspended");
    assert(runtime_suspended(sys / "class" / "drm" / "renderD129" / "device"));
    assert(!runtime_suspended(sys / "class" / "drm" / "renderD128" / "device"));
    std::filesystem::remove_all(sys);

    struct Candidate
    {
        std::string device;
        bool deferred = false;
        int backend = 0;
    };
    std::vector<Candidate> candidates{{"", true, 7}, {"/dev/dri/renderD129", false, 3}};
    expand_deferred(candidates, 0, {"0", "1"});
    assert(candidates.size() == 3);
    assert(candidates[0].device == "0" && !candidates[0].deferred && candidates[0].backend == 7);
    assert(candidates[1].device == "1" && !candidates[1].deferred && candidates[1].backend == 7);
    assert(candidates[2].device == "/dev/dri/renderD129" && candidates[2].backend == 3);
    candidates = {{"", true, 7}, {"/dev/dri/renderD129", false, 3}};
    expand_deferred(candidates, 0, {});
    assert(candidates.size() == 1 && candidates[0].device == "/dev/dri/renderD129");
}

// Without dav1d and without a graphics card for it, AV1 has no decoder: it isn't
// left to one that opens and then fails at every picture.
static void av1_without_a_card_needs_dav1d()
{
    AVCodec own{}, dav1d{}, h264{};
    own.name = "av1";
    dav1d.name = "libdav1d";
    h264.name = "h264";
    assert(!DecoderSelection::decodes_in_software(&own));
    assert(DecoderSelection::decodes_in_software(&dav1d) && DecoderSelection::decodes_in_software(&h264));

    // This machine's own: with every card it has tried, only one that can work is left.
    char error[256]{};
    void* player = nectarlink_video_player_create("av1", error, sizeof(error));
    if (api().find_decoder("libdav1d")) {
        assert(player);
    }
    while (player && std::strcmp(nectarlink_video_decoder_backend(player), "software") != 0) {
        if (!nectarlink_video_decoder_next_device(player, error, sizeof(error))) {
            nectarlink_video_decoder_destroy(player);
            player = nullptr;
        }
    }
    if (player) {
        assert(std::strcmp(static_cast<DecoderSelection*>(player)->codec->name, "av1") != 0);
        nectarlink_video_decoder_destroy(player);
    }
}

int main(int argc, char** argv)
{
    if (argc == 2 && std::strcmp(argv[1], "cuda-stub") == 0)
        assert(video_devices(AV_HWDEVICE_TYPE_CUDA).empty());
    sleeping_gpus_go_last();
    av1_without_a_card_needs_dav1d();
    const uint8_t keyframe[] = {
        0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xc0, 0x0a, 0xd9, 0x04, 0x26, 0xc0, 0x44, 0x00, 0x00, 0x03, 0x00,
        0x04, 0x00, 0x00, 0x03, 0x00, 0xc8, 0x3c, 0x48, 0x99, 0x20, 0x00, 0x00, 0x00, 0x01, 0x68, 0xcb, 0x83,
        0xcb, 0x20, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x0a, 0xf1, 0x18, 0xa0, 0x00, 0x27, 0xa7, 0x1c, 0x00,
        0x04, 0xbe, 0x23, 0x80, 0x00, 0x82, 0xec, 0x9c, 0x9c, 0x9d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75,
        0xd7, 0x5e,
    };
    Decoder decoder;
    const AVCodec* codec = decoder.functions.find_decoder("h264");
    assert(codec);
    decoder.initialize_software(codec);
    decoder.functions.check(decoder.functions.new_packet(decoder.packet, sizeof(keyframe)), "Allocate packet");
    std::memcpy(decoder.packet->data, keyframe, sizeof(keyframe));
    decoder.functions.check(decoder.functions.send_packet(decoder.context, decoder.packet), "Send packet");
    decoder.functions.check(decoder.functions.receive_frame(decoder.context, decoder.hardware), "Receive picture");
    const auto picture = decoded_picture(decoder, decoder.hardware);
    assert(picture.width == 64 && picture.height == 64);
    assert(picture.y && picture.uv && picture.stride_y >= 64 && picture.stride_uv >= 64);

    AVFrame* planar = decoder.functions.frame_alloc();
    assert(planar);
    uint8_t y[] = {1, 2, 3, 4, 0, 0, 5, 6, 7, 8, 0, 0};
    uint8_t u[] = {11, 12, 0};
    uint8_t v[] = {21, 22, 0};
    planar->width = 5;
    planar->height = 3;
    planar->format = AV_PIX_FMT_YUV420P;
    planar->data[0] = y;
    planar->data[1] = u;
    planar->data[2] = v;
    planar->linesize[0] = 6;
    planar->linesize[1] = 3;
    planar->linesize[2] = 3;
    const auto converted = decoded_picture(decoder, planar);
    assert(converted.width == 4 && converted.height == 2);
    assert(converted.stride_y == 6 && converted.stride_uv == 4);
    assert(converted.uv[0] == 11 && converted.uv[1] == 21);
    assert(converted.uv[2] == 12 && converted.uv[3] == 22);
    uint8_t nv12[] = {11, 21, 12, 22, 0, 0};
    planar->format = AV_PIX_FMT_NV12;
    planar->data[1] = nv12;
    planar->data[2] = nullptr;
    planar->linesize[1] = 6;
    const auto packed = decoded_picture(decoder, planar);
    assert(packed.width == 4 && packed.height == 2 && packed.stride_uv == 6);
    assert(packed.uv == nv12);
    // 10 bits, in planes: P010 has them at the top and the colors in pairs.
    uint16_t wide_y[] = {64, 940, 1023, 0, 1, 2, 3, 4};
    uint16_t wide_u[] = {512, 100};
    uint16_t wide_v[] = {700, 1};
    planar->width = 4;
    planar->height = 2;
    planar->format = AV_PIX_FMT_YUV420P10;
    planar->color_trc = AVCOL_TRC_ARIB_STD_B67;
    planar->colorspace = AVCOL_SPC_BT2020_NCL;
    planar->data[0] = reinterpret_cast<uint8_t*>(wide_y);
    planar->data[1] = reinterpret_cast<uint8_t*>(wide_u);
    planar->data[2] = reinterpret_cast<uint8_t*>(wide_v);
    planar->linesize[0] = 8;
    planar->linesize[1] = 4;
    planar->linesize[2] = 4;
    const auto wide = played_picture(decoder, planar);
    assert(wide.wide && wide.width == 4 && wide.height == 2 && wide.stride_y == 8 && wide.stride_uv == 8);
    assert(wide.transfer == 18 && wide.matrix == 9 && !wide.full_range);
    const auto* shifted = reinterpret_cast<const uint16_t*>(wide.y);
    assert(shifted[0] == 64 << 6 && shifted[2] == 1023 << 6 && shifted[7] == 4 << 6);
    const auto* pairs = reinterpret_cast<const uint16_t*>(wide.uv);
    assert(pairs[0] == 512 << 6 && pairs[1] == 700 << 6 && pairs[2] == 100 << 6 && pairs[3] == 1 << 6);
    decoder.functions.frame_free(&planar);

    char error[256]{};
    void* aac_enc = nectarlink_video_aac_encoder_create(48000, 2, error, sizeof(error));
    void* aac_dec = nectarlink_video_aac_decoder_create(error, sizeof(error));
    assert(aac_enc && aac_dec);
    std::vector<int16_t> pcm(4096 * 2, 1000);
    assert(nectarlink_video_aac_encoder_send(aac_enc, pcm.data(), 4096, error, sizeof(error)) == 0);
    assert(nectarlink_video_aac_encoder_send(aac_enc, nullptr, 0, error, sizeof(error)) == 0);
    const uint8_t* aac_bytes = nullptr;
    size_t aac_len = 0;
    int packets = 0;
    size_t total_decoded_frames = 0;
    while (nectarlink_video_aac_encoder_receive(aac_enc, &aac_bytes, &aac_len, error, sizeof(error)) == 1) {
        assert(aac_bytes && aac_len > 0);
        ++packets;
        const uint32_t full_len = static_cast<uint32_t>(7 + aac_len);
        // ADTS header for AAC-LC (profile=1), 48 kHz (freq_idx=3), 2 channels (chan_cfg=2).
        std::vector<uint8_t> adts = {
            0xFF,
            0xF1,
            static_cast<uint8_t>((1 << 6) | (3 << 2)),
            static_cast<uint8_t>((2 << 6) | ((full_len >> 11) & 0x03)),
            static_cast<uint8_t>((full_len >> 3) & 0xFF),
            static_cast<uint8_t>(((full_len & 0x07) << 5) | 0x1F),
            0xFC,
        };
        adts.insert(adts.end(), aac_bytes, aac_bytes + aac_len);
        assert(nectarlink_video_aac_decoder_send(aac_dec, adts.data(), adts.size(), error, sizeof(error)) == 0);
        const int16_t* dec_pcm = nullptr;
        size_t dec_frames = 0;
        int sr = 0, ch = 0;
        while (nectarlink_video_aac_decoder_receive(aac_dec, &dec_pcm, &dec_frames, &sr, &ch, error, sizeof(error)) == 1) {
            assert(dec_pcm && dec_frames > 0 && sr == 48000 && ch == 2);
            total_decoded_frames += dec_frames;
        }
    }
    assert(packets > 0 && total_decoded_frames > 0);
    nectarlink_video_aac_encoder_destroy(aac_enc);
    nectarlink_video_aac_decoder_destroy(aac_dec);
}
