# Separate editor window lifetime from draft lifetime

AniTrack reuses the native entry editor to retain its size and position, but each opening starts a fresh draft from the selected list entry. Confirmations use a modal in the requesting webview so the draft stays mounted and each prompt can reuse the existing window. We tried separate native windows, but independent movement did not justify creating a webview for each answer.
