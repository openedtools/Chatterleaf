// "More about this": the longer explanation folded away under a setting, closed until opened. A
// warning, or anything the person has to do, is never put here: those stay in view.

export const MORE: Record<string, string[]> = {
  microphone: ['You can change it while you record: the new microphone takes over and the recording goes on.'],
  'system-audio': [
    'Your voice and the other side are mixed into one recording. The Mac asks once for permission, under Screen & System Audio Recording.',
    'Headphones help: without them the microphone also hears the other side from your speakers.',
  ],
  'transcript-only': [
    'Sound is turned into words in memory and then let go. With no audio there is nothing to go back to, so such a meeting cannot be transcribed again and its speakers cannot be detected.',
  ],
  'live-preview': ['The lighter words are a quick guess from the last few seconds. The finished line is heard again as a whole, so it can differ.'],
  'save-folder': ['Each meeting gets a folder of its own, with its audio and its transcript. You are asked before a folder that a cloud service copies is used.'],
  'speech-model': [
    'Parakeet finds the language by itself among 25 European ones and is the quickest. Choose a Whisper model for a meeting in any other language.',
    'Each download comes from the page behind its Source link, at one fixed version. Its size and fingerprint (SHA-256) are checked before it is used, and a file that fails is set aside.',
  ],
  'live-service': [
    'Soniox is sent the sound as you speak, through an encrypted connection, and sends back the words and who said them. It says it does not keep sound or words from this kind of use, and does not train on them. It charges for as long as the recording\u2019s connection is open, pauses included.',
    'If the connection drops, the key is refused or you turn cloud services off, the speech model on this computer goes on from the same words, so keep one downloaded. You are told once.',
  ],
  'confidence-dots': [
    'The dot is the model\u2019s own estimate: amber when it was a little unsure of a line, red when it was very unsure. A line with no dot can still be wrong, so check names and numbers.',
  ],
  'speaker-model': [
    'Each voice is turned into a list of numbers and compared with the others in the meeting. The numbers stay in your library on this computer. Detecting speakers needs the meeting\u2019s audio, so do it before the audio is deleted.',
  ],
  'summary-model': [
    'A model on this computer keeps everything here, and is slower. A cloud model is quicker and usually writes better, and receives the transcript and your notes each time you ask, and when a name or a summary is made by itself after a recording.',
    'Keys are kept in the system\u2019s credential store, never in a file, and are not shown again.',
  ],
  'auto-name': ['Only a meeting that still has its first, dated name is given one. The start of its transcript is read by the model chosen above.'],
  'name-format': ['A field with nothing to say, such as the folder of a meeting in no folder, is left out along with the dash or comma beside it. Meetings already named keep their names.'],
  cloud: [
    'A cloud service is any company whose computers do the work instead of yours. With this off, no transcript, note or sound is sent to one, even if a key is saved.',
    'Turning it off takes effect at once, also in the middle of a recording or a summary. A summary you already had is kept, and a model on this computer finishes what it is doing.',
  ],
  retention: [
    'A recording\u2019s time counts from when it ended. Its page says when its audio goes, and has a button to keep it.',
    'Deleted audio goes to the Bin first, so it can be put back until the Bin is emptied.',
  ],
  reminder: ['It never holds up a recording. The page behind its Read more link has words you can say or paste into an invitation.'],
  notifications: ['It says only that a recording started or was saved, never the meeting\u2019s name, as notifications can show on a locked or shared screen. The system asks once whether Chatterleaf may show them.'],
  'close-window': ['While you record with the window closed, the small floating recorder stays, with the time and a way back.'],
};
