import { useState } from "react";

/** Confirms deleting a chat, and says what would be left behind. */
export default function DeleteChat({
  name,
  rated,
  onDelete,
  onCancel,
}: {
  name: string;
  rated: number;
  onDelete: (ratings: boolean) => void;
  onCancel: () => void;
}) {
  const [ratings, setRatings] = useState(true);
  return (
    <div className="modal-back">
      <div className="modal" role="dialog" aria-modal="true" aria-labelledby="delete-chat-title">
        <h2 id="delete-chat-title">Delete this chat?</h2>
        <p className="muted small">
          Its messages are deleted for good. What {name} remembers about you stays in Memories, where you can delete it.
        </p>
        {rated > 0 && (
          <label className="check">
            <input type="checkbox" checked={ratings} onChange={(e) => setRatings(e.target.checked)} />
            Also delete the {rated === 1 ? "reply" : `${rated} replies`} you rated here. If you keep {rated === 1 ? "it" : "them"}, {name} can
            still learn from {rated === 1 ? "it" : "them"}.
          </label>
        )}
        <div className="row end">
          <button className="ghost" onClick={onCancel}>
            Cancel
          </button>
          <button className="danger" autoFocus onClick={() => onDelete(rated > 0 && ratings)}>
            Delete chat
          </button>
        </div>
      </div>
    </div>
  );
}
