# Third-party notices

Chatterleaf itself is under the GNU Affero General Public License version 3 (`LICENSE.md`). Parts of the Mac and Windows app come from an earlier open-source project and are used under the MIT licence. This is its notice:

```
MIT License

Copyright (c) 2024 Zackriya Solutions

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

Chatterleaf also uses the components and models below. Models are downloaded only when you ask for them, and each stays under its own licence.

## Speech and speaker models

* **Parakeet TDT 0.6B v3** (NVIDIA), speech recognition. Licence: Creative Commons Attribution 4.0 (CC BY 4.0). The computer apps use an ONNX conversion and the iPhone and iPad app a Core ML conversion by FluidInference; both are downloaded from Hugging Face.
* **Whisper** (OpenAI), speech recognition, through the whisper.cpp model files (`ggerganov/whisper.cpp` on Hugging Face). Licence: MIT.
* **WeSpeaker ResNet34 (VoxCeleb)**, speaker detection, as the ONNX export published by the sherpa-onnx project (k2-fsa). WeSpeaker is licensed under the Apache License 2.0. Confirm the terms of the pretrained model on its model card before redistributing it.
* **Nemotron-3-Diarization** (NVIDIA), optional better speaker detection. Licence: OpenMDW 1.1. Chatterleaf downloads a copy converted from the ONNX export by Enes Altun (`altunenes/parakeet-rs` on Hugging Face) and made smaller; the licence is published beside it.
* The way that model's memory of each voice is kept follows **NVIDIA NeMo** (Apache License 2.0) and the Rust version in **parakeet-rs** (Copyright (c) 2025 Enes Altun, MIT licence).
* **Silero VAD**, voice activity detection, through the silero-rs crate. Licence: MIT.

## Summary models (optional downloads)

* **Qwen 3.5** (2B and 4B, GGUF files from `unsloth` on Hugging Face). Licence as stated on the model card (Qwen models have been released under the Apache License 2.0); confirm on the card.
* **Gemma 3** (1B and 4B, GGUF files from `bartowski` on Hugging Face). Subject to the Gemma Terms of Use.

## Engines and libraries

* **ONNX Runtime** 1.22 (Microsoft), bundled with the app. Licence: MIT.
* **whisper.cpp** and **llama.cpp** (ggml), through the whisper-rs and llama-cpp-2 crates. Licence: MIT.
* **FluidAudio** 0.18.2 (FluidInference), runs the speech model on iPhone and iPad. Licence: Apache 2.0. It includes fastcluster (Daniel Müllner and Google Inc., BSD licence) and NeMo text processing (Apache 2.0). The full texts are in the app, under Settings, About, Licences.
* **whatlang** 0.16 (Serhii Potapov), finds the language of a transcript in the desktop app. Licence: MIT.
* **d3-force** with d3-dispatch, d3-quadtree and d3-timer (Mike Bostock), the layout of the people map. Licence: ISC.
* **FFmpeg** 8.0.1, bundled as a separate program for audio conversion (the "essentials" build). That build is licensed under the GNU General Public License version 3. FFmpeg is a trademark of Fabrice Bellard.
* **Tauri**, **Next.js**, **React**, **BlockNote** and the other open-source packages listed in `frontend/package.json` and `frontend/src-tauri/Cargo.toml`, each under its own licence (mostly MIT or Apache 2.0).

## Fonts

* **Source Serif 4** and **Source Sans 3** (Adobe), bundled through the fontsource packages. Licence: SIL Open Font License 1.1.
