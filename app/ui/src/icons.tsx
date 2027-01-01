// A few line icons, drawn for these apps on a 20 x 20 grid.
const PATHS = {
  today: "M4 5.5h12v11H4zM4 9h12M7.5 3.5v3M12.5 3.5v3",
  all: "M3.5 5h13M3.5 10h13M3.5 15h13",
  task: "M4 4h12v12H4zM7 10l2.2 2.2L13.2 8",
  note: "M5 3.5h7l3.5 3.5v9.5H5zM7.8 9.5h4.6M7.8 12.7h4.6",
  journal: "M5.5 3.5h10v13h-10a1.5 1.5 0 0 1 0-3h10M4 15V5a1.5 1.5 0 0 1 1.5-1.5",
  reminder: "M10 3.5a4.5 4.5 0 0 1 4.5 4.5c0 4 1.5 5 1.5 5H4s1.5-1 1.5-5A4.5 4.5 0 0 1 10 3.5zM8.3 16a1.8 1.8 0 0 0 3.4 0",
  question: "M10 17a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM7.9 8.2a2.1 2.1 0 1 1 3 1.9c-.6.3-.9.7-.9 1.4M10 13.7h.01",
  action: "M11 3L4.5 11.2h4.6L8.6 17l6.9-8.4h-4.7z",
  settings: "M3.5 6h7M14.5 6h2M3.5 14h2M9.5 14h7M12.5 4v4M7.5 12v4",
  mic: "M10 3a2.2 2.2 0 0 1 2.2 2.2v4.3a2.2 2.2 0 0 1-4.4 0V5.2A2.2 2.2 0 0 1 10 3zM5 9.5a5 5 0 0 0 10 0M10 14.5V17",
  talk: "M3.5 8.5v3M6.7 6v8M10 3.5v13M13.3 6v8M16.5 8.5v3",
  keyboard: "M2.8 5.5h14.4v9H2.8zM5.5 8.3h.01M8.5 8.3h.01M11.5 8.3h.01M14.5 8.3h.01M6.5 11.7h7",
  search: "M9 14.5a5.5 5.5 0 1 0 0-11 5.5 5.5 0 0 0 0 11zM13 13l3.5 3.5",
  back: "M12 4.5L6.5 10l5.5 5.5",
  next: "M8 4.5l5.5 5.5L8 15.5",
  check: "M4.5 10.5l3.5 3.5 7.5-8",
  close: "M5 5l10 10M15 5L5 15",
  trash: "M4 6h12M8 6V4h4v2M5.5 6l.7 10h7.6l.7-10",
  copy: "M7.5 7.5h8v9h-8zM12.5 7.5v-4h-8v9h3",
  undo: "M4.5 9.5a5.6 5.6 0 1 1 1.4 4.2M4.2 5v4.5h4.5",
  send: "M10 16V4.5M5.5 9L10 4.5 14.5 9",
  stop: "M6 6h8v8H6z",
  warn: "M10 3.5l7 12.5H3zM10 8.5v3.5M10 14h.01",
} as const;
export type IconName = keyof typeof PATHS;

export function Icon({ name, size = 18 }: { name: IconName; size?: number }) {
  return (
    <svg className="icon" width={size} height={size} viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={PATHS[name]} />
    </svg>
  );
}
