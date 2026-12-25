# Third-party notices

Chatterleaf itself is under the GNU Affero General Public License version 3 (`LICENSE.md`).

It uses the components and models below. Models are downloaded only when you ask for them, and each stays under its own licence.

## Speech and speaker models

* **Parakeet TDT 0.6B v3** (NVIDIA), speech recognition. Licence: Creative Commons Attribution 4.0 (CC BY 4.0). The computer apps use an ONNX conversion and the iPhone and iPad app a Core ML conversion by FluidInference; both are downloaded from Hugging Face.
* **Whisper** (OpenAI), speech recognition, through the whisper.cpp model files (`ggerganov/whisper.cpp` on Hugging Face). Licence: MIT.
* **WeSpeaker ResNet34 (VoxCeleb)**, speaker detection, as the ONNX export published by the sherpa-onnx project (k2-fsa). WeSpeaker is licensed under the Apache License 2.0. Confirm the terms of the pretrained model on its model card before redistributing it.
* **Speaker diarization community-1** (pyannote), with WeSpeaker voice embeddings and the VBx clustering parameters of BUT Speech@FIT, optional speaker detection on iPhone and iPad. Licence: Creative Commons Attribution 4.0 ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). Chatterleaf downloads a changed version, converted to Core ML by FluidInference (`FluidInference/speaker-diarization-coreml` on Hugging Face).
* **Nemotron-3-Diarization** (NVIDIA), optional better speaker detection. Licence: OpenMDW 1.1. Chatterleaf downloads a copy converted from the ONNX export by Enes Altun (`altunenes/parakeet-rs` on Hugging Face) and made smaller; the licence is published beside it.
* The way that model's memory of each voice is kept follows **NVIDIA NeMo** (Apache License 2.0) and the Rust version in **parakeet-rs** (Copyright (c) 2025 Enes Altun, MIT licence).
* **Silero VAD**, voice activity detection, through the silero-rs crate. Licence: MIT.

## Summary models (optional downloads)

* **Qwen 3.5** (2B and 4B, GGUF files from `unsloth` on Hugging Face). Licence as stated on the model card (Qwen models have been released under the Apache License 2.0); confirm on the card.
* **Gemma 3** (1B and 4B, GGUF files from `bartowski` on Hugging Face). Subject to the Gemma Terms of Use.

## Engines and libraries

* **ONNX Runtime** 1.22 (Microsoft), bundled with the app. Licence: MIT.
* **whisper.cpp** and **llama.cpp** (ggml), through the whisper-rs and llama-cpp-2 crates. Licence: MIT.
* **FluidAudio** 0.18.2 (FluidInference), runs the speech and speaker models on iPhone and iPad. Licence: Apache 2.0. It includes fastcluster (Daniel Müllner and Google Inc., BSD licence) and NeMo text processing (Apache 2.0). The full texts are in the app, under Settings, About, Licences.
* **whatlang** 0.16 (Serhii Potapov), finds the language of a transcript in the desktop app. Licence: MIT.
* **d3-force** with d3-dispatch, d3-quadtree and d3-timer (Mike Bostock), the layout of the people map. Licence: ISC.
* **FFmpeg** 8.0.1, bundled as a separate program for audio conversion (the "essentials" build). That build is licensed under the GNU General Public License version 3. FFmpeg is a trademark of Fabrice Bellard.
* **Tauri**, **Next.js**, **React** and the other open-source packages listed in `desktop/package.json`, `desktop/src-tauri/Cargo.toml` and `desktop/model-runner/Cargo.toml`, each under its own licence (mostly MIT or Apache 2.0).

## Fonts

* **Source Serif 4** and **Source Sans 3** (Adobe), bundled through the fontsource packages. Licence: SIL Open Font License 1.1.
