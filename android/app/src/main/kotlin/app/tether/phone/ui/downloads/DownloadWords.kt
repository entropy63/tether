package app.tether.phone.ui.downloads

import app.tether.phone.link.DownloadLook
import app.tether.phone.link.DownloadsDesk

/** The app's own words for every code of `why` in docs/downloads.md. [pc] is the PC's name. */
fun whyText(code: String?, pc: String): String = when (code) {
    // Not from the PC.
    DownloadLook.MAYBE_ADDED -> "$pc did not answer. It may have been added all the same: look at Downloads first."
    DownloadsDesk.CANNOT_KEEP -> "Gopeed Custom cannot leave the file on $pc now, so nothing was removed."
    // From Tether on the PC.
    "off" -> "Downloads are switched off on $pc."
    "not_running" -> "Gopeed Custom is not running."
    "no_gopeed" -> "Gopeed Custom was not found on $pc."
    "no_answer" -> "$pc did not answer. Try again."
    "door_closed" -> "Gopeed Custom does not let Tether in."
    "not_allowed" -> "Tether runs as administrator on $pc and cannot start it. Start it there."
    // Refused.
    "bad_request" -> "$pc did not understand that."
    "unknown_action" -> "Update Tether on $pc to do this."
    "too_large" -> "That is too large."
    "no_such" -> "This download is no longer there."
    "wrong_state" -> "That does not work right now."
    "still_working" -> "$pc is still working on it."
    "busy" -> "Gopeed Custom is busy. Try again in a moment."
    "closing" -> "Gopeed Custom is closing."
    "bad_link" -> "This is not a link that can be downloaded."
    "bad_torrent" -> "This is not a torrent file."
    "too_many_looks" -> "$pc is looking at too many links. Try again in a moment."
    "no_such_look" -> "That took too long. Check the link again."
    "not_ready" -> "$pc is not done looking yet."
    "bad_folder" -> "This folder is no longer offered. Choose another one."
    "bad_files" -> "These files cannot be chosen."
    // A download, a look or an unpacking failed.
    "nobody_found" -> "Nobody was found who shares this."
    "not_found" -> "The file is not on the server."
    "needs_sign_in" -> "The website wants you to sign in first."
    "server_busy" -> "The server is busy. Try again later."
    "server_error" -> "The server has a problem."
    "refused" -> "The server refused."
    "no_connection" -> "$pc could not reach the server."
    "timeout" -> "The server took too long to answer."
    "bad_certificate" -> "The connection to the server is not safe."
    "changed" -> "The file on the server has changed."
    "damaged" -> "The file is damaged."
    "disk_full" -> "The disk is full."
    "no_access" -> "Windows does not allow access to the folder."
    "missing" -> "The file is no longer on $pc."
    "unsafe_name" -> "The archive has file names that are not safe."
    "bad_name" -> "Windows does not allow this file name."
    "already_there" -> "A file with this name is already there."
    "unsupported" -> "This kind of file is not supported."
    "needs_password" -> "The archive needs a password."
    "wrong_password" -> "The password is wrong."
    "no_archive" -> "This is not an archive."
    "archive_kept" -> "Unpacked, but the archive could not be deleted."
    "not_finished" -> "The download is not finished."
    // Files stayed.
    "no_bin" -> "This drive has no Recycle Bin."
    "too_big" -> "It is too big for the Recycle Bin."
    "in_use" -> "Another program is using the file."
    "shared" -> "Another download uses the same file."
    "finished" -> "The download has finished in the meantime."
    "wrong_name" -> "The file has another name now."
    "there_before" -> "The file was there before the download."
    "other_file" -> "Another file is in its place."
    else -> "Something went wrong on $pc."
}

/** Of [of] that were wanted, [missing] are not being downloaded. */
fun missingText(missing: Int, of: Int): String =
    if (of <= 1) "This could not be added" else "$missing of $of could not be added"
