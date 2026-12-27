import type { Destination } from "../lib/types";

/** Plain words for where messages go. */
export function destinationText(d: Destination): string {
  const at = d.host && d.host !== d.name ? ` (${d.host})` : "";
  if (d.place === "thisComputer") return `Stays on this computer: ${d.name}`;
  if (d.place === "network") return `Sent to another device on your network: ${d.name}${at}`;
  return `Sent over the internet to ${d.name}${at}`;
}

export default function DestinationLabel({ d }: { d: Destination | null }) {
  if (!d) return null;
  return <div className={`destination ${d.place}`}>{destinationText(d)}</div>;
}
