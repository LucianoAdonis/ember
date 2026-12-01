const hues = [12, 28, 340, 280, 200, 160];

export default function Avatar({ src, name, size = 40 }: { src: string | null; name: string; size?: number }) {
  if (src) return <img className="avatar" src={src} alt="" style={{ width: size, height: size }} />;
  const hue = hues[(name.charCodeAt(0) || 0) % hues.length];
  return (
    <div
      className="avatar avatar-initial"
      style={{ width: size, height: size, fontSize: size * 0.42, background: `hsl(${hue} 45% 32%)` }}
      aria-hidden
    >
      {(name.trim()[0] ?? "?").toUpperCase()}
    </div>
  );
}
