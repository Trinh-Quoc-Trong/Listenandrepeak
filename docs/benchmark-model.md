# Kết quả benchmark model

Ngày 2026-12-25. Máy: i5-14400F, RTX 3060 12 GB, Ubuntu 26.04.

## Kết luận

| Việc | Model chọn | Chạy trên | License |
|---|---|---|---|
| STT | Cohere Transcribe 2.0 (2B, Q5_K_M) | GPU, Vulkan | Apache-2.0 |
| STT dự phòng | Cohere Transcribe 2.0 Nano (450M, Q8_0) | CPU hoặc GPU yếu | Apache-2.0 |
| TTS | ZeroTTS int8 (202M) | CPU, 4 luồng | MIT |

Không cần TensorRT hay CUDA: độ trễ đã thấp hơn mức người dùng nhận ra, và Vulkan chạy được trên GPU của nhiều hãng.

## STT

WER (%), thấp hơn là tốt hơn. "Từ Anh" là tỷ lệ từ tiếng Anh nhận đúng trong câu tiếng Việt. Độ trễ là p50 cho clip khoảng 3,5 s của tập `tech`.

| Model | tech | cs_med | FLEURS vi | Tiếng Anh | Từ Anh (tech) | Độ trễ | VRAM |
|---|---|---|---|---|---|---|---|
| **Cohere 2.0 2B Q5** | **20,97** | 11,80 | **2,58** | 1,97 | **71,6%** | 74 ms | 1,9 GB |
| Cohere 2.0 Nano Q8 | 26,88 | 14,18 | 4,87 | 1,92 | 62,5% | **34 ms** | 0,8 GB |
| Cohere Nano Q8, CPU | 26,91 | – | – | – | 62,4% | 188 ms | 0 |
| VietNote offline int8, CPU, cấm thương mại | 26,98 | **11,74** | 6,24 | 7,90 | 57,4% | 58 ms | 0 |
| Gipformer 1.5 int8, CPU, cấm thương mại | 27,92 | 17,42 | 5,92 | 81,33 | 40,5% | 64 ms | 0 |
| Qwen3-ASR 1.7B Q5 | 29,20 | 15,83 | 5,92 | 2,27 | 64,2% | 127 ms | 2,0 GB |
| Qwen3-ASR 0.6B Q8 | 37,19 | 21,83 | 8,71 | **1,86** | 45,5% | 80 ms | 1,4 GB |
| Whisper large-v3-turbo Q8 | 38,85 | 20,24 | 10,06 | 3,41 | 55,9% | 254 ms | 1,0 GB |
| Nemotron 3.5 streaming Q8 | 45,28 | 16,05 | 11,40 | 2,81 | 27,6% | 89 ms | 0,9 GB |

Tập đo: `tech` 250 clip YouTube công nghệ (vi-asr-tech-test), `cs_med` 120 clip y khoa Việt–Anh (ViMedCSS), FLEURS vi 120 clip, LibriSpeech test-clean 100 clip.

## TTS

24 câu, trong đó 12 câu trộn Việt–Anh, 8 câu có số và viết tắt, 4 câu về lập trình.

| Model | Âm thanh đầu tiên p50 / p95 | RTF p50 | WER nghe lại (Cohere / Whisper) |
|---|---|---|---|
| **ZeroTTS int8, CPU 4 luồng** | **56 / 77 ms** | 0,36 | 5,41 / 10,39 |
| VieNeu v3 Turbo, GPU PyTorch | 71 / 80 ms | 0,38 | 6,28 / 7,79 |
| ZeroTTS int8, CPU 6 luồng | 89 / 208 ms | 0,38 | – |
| VieNeu v3 Turbo int8, CPU 6 luồng | 179 / 231 ms | 0,37 | 6,93 / 8,01 |
| ZeroTTS fp32, CPU 6 luồng | 184 / 435 ms | 0,83 | 5,84 / 7,79 |
| VieNeu v3 Nano, CPU 6 luồng | 582 / 835 ms | 0,15 | 6,06 / 7,14 |

## Giới hạn của phép đo

- Clip `tech` bị cắt ngắn và transcript có lỗi, nên WER của mọi model đều cao. Chỉ dùng tập này để so sánh giữa các model.
- WER nghe lại chỉ có 24 câu, nên chênh lệch 1–2 điểm không có ý nghĩa. Hai model STT cho thứ hạng khác nhau.
- Chưa đo độ tự nhiên của giọng. Người dùng cần nghe và chọn giọng.
- Chưa đo giọng nói thật của người dùng.
- VieGem-ASR (cấm thương mại, cần quyền truy cập model gốc), Parakeet-vi, OmniVoice, VoxCPM2 và Drama 3 không được đo. Hai model cuối vượt trần 4 GB VRAM theo model card; OmniVoice không có streaming.
