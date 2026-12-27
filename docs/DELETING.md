# What deleting in Ember erases

Ember keeps everything in one database file, `ember.db`, in its data folder. While Ember runs there is a second file beside it, `ember.db-wal`, with the latest changes. Deleted text is overwritten in the database, and the second file is emptied right after each deletion.

## What each button removes

| You delete | Removed | Stays |
| --- | --- | --- |
| A message, or "Delete this and everything after" | The message and all its versions. Rewinding also removes a summary that covered it. | Your rating of it, with a copy of the reply. After deleting a single message: a summary that mentions it. |
| A chat, with "Also delete the replies you rated" | Messages, scenario, summary, ratings, and the liked examples made from them. | Memories, learned style notes, branches of the chat (they are chats of their own). |
| A chat, without it | Messages, scenario and summary. | The above, plus ratings and liked examples. |
| A rating (press the thumb again) | The rating, its note and its liked example. | Style notes already learned from it. |
| A character | The character with all chats, memories, ratings, examples and style notes. | Nothing of it. Settings saved with "Use as defaults" stay: they hold sliders, voice, content, consistency and model, not chats. |
| "Erase everything" | All of it, and the file is rebuilt. | An empty database. |

If the same reply is liked in two chats, deleting one chat keeps the other's example, with the line from that other chat.

## What Ember can't erase

- **Some old ratings.** Version 0.3.0 didn't record which chat a rating came from. If you deleted the rated reply in 0.3.0, Ember can't tell its chat any more. The delete dialog counts these. They go with the character or with "Erase everything".
- **Old copies made by "Use as defaults".** Version 0.3.0 saved the whole character, liked replies included. Ember reduces that copy to the settings the next time you rate a reply, delete a character, delete a chat together with its rated replies, or press the button again. With a locked vault it waits until one of these happens unlocked.
- **A summary being written.** If the model is summarizing a chat while you delete a message or rewind, the summary can still mention what you deleted. Check it in the chat and edit it. The same happens in version 0.3.0.
- **Style notes.** They are the model's own words about many replies, so Ember can't tell which chat a line came from. If notes are being learned while you delete a chat, they can still draw on it. Read and edit them in the studio.
- **Edited text.** The earlier wording can stay in `ember.db-wal` until the next deletion or until Ember closes.
- **Files in use.** If another program, such as a backup or a second Ember, is reading the database during a deletion, old text can stay in `ember.db-wal` until the next deletion or until everything closes. Only "Erase everything" tells you when this happens, and it can take several seconds to check.
- **Copies outside Ember.** Exports you saved, backups, file history, sync folders and deleted-file recovery. SSDs can keep old blocks where no app can reach them. Full-disk encryption is what protects against that.
- **What a cloud engine received.** If a character uses one, its provider got the messages and applies its own rules. Local engines may keep logs too.

The vault encrypts what you write, not when you wrote it or how many messages there are.

## If the file is damaged

Ember opens and your chats stay readable even if the ratings are damaged. You can still delete messages and chats, but not ratings. Deleting a character or a chat with its ratings, exporting and "Erase everything" fail and change nothing.

Other damage can be harder to notice. If part of the lists Ember uses to find characters, chats or messages is damaged, a deletion can look finished while the text is still in the file. The same happens in version 0.3.0. If something you deleted comes back, or Ember reports a malformed database, don't rely on its delete buttons.

To erase everything from a damaged file, close Ember and delete its data folder.

A read-only or locked file can still be read, as long as its folder can be written to, but nothing in it can be deleted. Ember shows an error and the data stays as it was.
