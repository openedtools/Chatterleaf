// Deleting a meeting, on the device that recorded it. Asked once, in plain words, because nothing
// is kept to bring it back from.

import SwiftUI
import VaultKit

extension View {
    /// The question, while `meeting` is set; `onDeleted` runs once it has gone.
    func deleteMeeting(_ meeting: Binding<VaultMeeting?>, onDeleted: @escaping (String) -> Void = { _ in }) -> some View {
        modifier(DeleteMeetingAlert(meeting: meeting, onDeleted: onDeleted))
    }
}

private struct DeleteMeetingAlert: ViewModifier {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(Assistant.self) private var assistant
    @Binding var meeting: VaultMeeting?
    let onDeleted: (String) -> Void

    func body(content: Content) -> some View {
        content.alert("Delete this meeting?", isPresented: Binding(get: { meeting != nil }, set: { if !$0 { meeting = nil } }), presenting: meeting) { meeting in
            Button("Cancel", role: .cancel) {}
            Button("Delete", role: .destructive) {
                assistant.forget(meeting.id)
                Task { if await housekeeper.deleteMeeting(meeting.id, vault: vault) { onDeleted(meeting.id) } }
            }
        } message: { meeting in
            Text("\u{201C}\(meeting.note.title)\u{201D}: its recording, transcript, notes and summary go"
                + (vault.isChosen ? " from all your devices" : "") + ". This cannot be undone.")
        }
    }
}
