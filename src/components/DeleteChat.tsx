import { useState } from "react";
import type { RatedInChat } from "../lib/types";

/** Confirms deleting a chat, and says what would be left behind. */
export default function DeleteChat({
  name,
  rated,
  onDelete,
  onCancel,
}: {
  name: string;
  /** null if the ratings could not be read. */
  rated: RatedInChat | null;
  onDelete: (ratings: boolean) => void;
  onCancel: () => void;
}) {
  const [ratings, setRatings] = useState(true);
  const here = rated?.here ?? 0;
  const unplaced = rated?.unplaced ?? 0;
  return (
    <div className="modal-back" onKeyDown={(e) => e.key === "Escape" && onCancel()}>
      <div className="modal" role="dialog" aria-modal="true" aria-labelledby="delete-chat-title">
        <h2 id="delete-chat-title">Delete this chat?</h2>
        <p className="muted small">
          Its messages are deleted for good. What {name} remembers about you stays in Memories, and what they learned
          about style stays in the studio. You can delete both there.
        </p>
        {here > 0 && (
          <label className="check">
            <input type="checkbox" checked={ratings} onChange={(e) => setRatings(e.target.checked)} />
            Also delete the {here === 1 ? "reply" : `${here} replies`} you rated here. If you keep {here === 1 ? "it" : "them"}, {name} can
            still learn from {here === 1 ? "it" : "them"}.
          </label>
        )}
        {unplaced > 0 && (
          <p className="muted small">
            {unplaced === 1 ? "One older rated reply stays" : `${unplaced} older rated replies stay`} on this computer. An earlier version of Ember
            didn't note which chat {unplaced === 1 ? "it was" : "they were"} from. {unplaced === 1 ? "It is" : "They are"} deleted with {name}.
          </p>
        )}
        {!rated && (
          <p className="error" role="alert">
            Ember couldn't check for replies you rated here. If there are any, their text stays on this computer.
          </p>
        )}
        <div className="row end">
          <button className="ghost" autoFocus onClick={onCancel}>
            Cancel
          </button>
          <button className="danger" onClick={() => onDelete(here > 0 && ratings)}>
            Delete chat
          </button>
        </div>
      </div>
    </div>
  );
}
