export default function AgeGate({ onConfirm }: { onConfirm: () => void }) {
  return (
    <div className="gate">
      <div className="gate-card">
        <div className="brand big">
          <span className="brand-mark">◆</span> Ember
        </div>
        <p>
          Ember is for adults. It runs companion characters on models on your own computer, and conversations can include
          mature themes.
        </p>
        <p className="muted">
          Every character in Ember is an adult (18 or over). Nothing you write is sent anywhere: chats, characters and
          pictures stay on this machine.
        </p>
        <button className="primary" onClick={onConfirm}>
          I am 18 or older
        </button>
      </div>
    </div>
  );
}
