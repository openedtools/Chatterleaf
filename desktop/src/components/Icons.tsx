// Small line icons, drawn in the text colour

const base = { width: 15, height: 15, viewBox: '0 0 16 16', fill: 'none', stroke: 'currentColor', strokeWidth: 1.3, strokeLinecap: 'round', strokeLinejoin: 'round', 'aria-hidden': true, focusable: false } as const;

export const FolderIcon = () => (
  <svg {...base}>
    <path d="M1.8 4.2v8.1c0 .5.4.9.9.9h10.6c.5 0 .9-.4.9-.9V5.9c0-.5-.4-.9-.9-.9H7.6L6.2 3.3H2.7c-.5 0-.9.4-.9.9z" />
  </svg>
);

export const StackIcon = () => (
  <svg {...base}>
    <rect x="2" y="5" width="12" height="8.5" rx="1" />
    <path d="M3.5 3.2h9M5 1.6h6" />
  </svg>
);

export const HomeIcon = () => (
  <svg {...base}>
    <path d="M2.2 7.4 8 2.6l5.8 4.8M3.8 6.2v7.2h8.4V6.2" />
  </svg>
);

export const CalendarIcon = () => (
  <svg {...base}>
    <rect x="2" y="3" width="12" height="11" rx="1.2" />
    <path d="M2 6.4h12M5.2 1.6v2.6M10.8 1.6v2.6" />
  </svg>
);

export const ClockIcon = () => (
  <svg {...base}>
    <circle cx="8" cy="8" r="6" />
    <path d="M8 4.6V8l2.3 1.5" />
  </svg>
);

export const ReadIcon = () => (
  <svg {...base}>
    <path d="M8 3.6C6.5 2.6 4.3 2.3 2 2.6v10c2.3-.3 4.5 0 6 1 1.5-1 3.7-1.3 6-1v-10c-2.3-.3-4.5 0-6 1zM8 3.6v10" />
  </svg>
);

export const ColumnsIcon = () => (
  <svg {...base}>
    <rect x="1.8" y="2.6" width="12.4" height="10.8" rx="1" />
    <path d="M5.6 2.6v10.8M10.2 2.6v10.8" />
  </svg>
);

export const WaveIcon = () => (
  <svg {...base}>
    <path d="M2 8h1.2M4.6 5.4v5.2M7 3v10M9.4 5.6v4.8M11.8 4.4v7.2M14 8h0" />
  </svg>
);

export const PromiseIcon = () => (
  <svg {...base}>
    <path d="M13.6 7.4V12c0 .9-.7 1.6-1.6 1.6H4c-.9 0-1.6-.7-1.6-1.6V4c0-.9.7-1.6 1.6-1.6h6.2M5.4 7.4l2.4 2.4 6-6.6" />
  </svg>
);

export const PeopleIcon = () => (
  <svg {...base}>
    <circle cx="6" cy="5.5" r="2.2" />
    <path d="M2.2 13c.4-2.2 1.9-3.4 3.8-3.4s3.4 1.2 3.8 3.4" />
    <circle cx="11.2" cy="6.2" r="1.7" />
    <path d="M10.6 9.7c1.6 0 2.8 1 3.2 2.8" />
  </svg>
);

export const GearIcon = () => (
  <svg {...base}>
    <circle cx="8" cy="8" r="2.1" />
    <path d="M8 1.6v1.8M8 12.6v1.8M1.6 8h1.8M12.6 8h1.8M3.5 3.5l1.3 1.3M11.2 11.2l1.3 1.3M3.5 12.5l1.3-1.3M11.2 4.8l1.3-1.3" />
  </svg>
);

export const MicIcon = () => (
  <svg {...base}>
    <rect x="5.8" y="1.8" width="4.4" height="7.6" rx="2.2" />
    <path d="M3.4 7.6a4.6 4.6 0 0 0 9.2 0M8 12.2v2" />
  </svg>
);

export const LinesIcon = () => (
  <svg {...base}>
    <path d="M3.5 1.8h6.2l2.8 2.8v9.6h-9z" />
    <path d="M5.6 7.2h4.8M5.6 9.6h4.8M5.6 12h3" />
  </svg>
);

export const ListIcon = () => (
  <svg {...base}>
    <path d="M5.6 4h8M5.6 8h8M5.6 12h8" />
    <circle cx="2.6" cy="4" r=".4" />
    <circle cx="2.6" cy="8" r=".4" />
    <circle cx="2.6" cy="12" r=".4" />
  </svg>
);

export const LockIcon = () => (
  <svg {...base}>
    <rect x="3" y="7" width="10" height="7.2" rx="1.2" />
    <path d="M5.2 7V5a2.8 2.8 0 0 1 5.6 0v2" />
  </svg>
);

export const LinkIcon = () => (
  <svg {...base}>
    <path d="M6.6 9.4l2.8-2.8M7.2 4.6l1.2-1.2a2.8 2.8 0 0 1 4 4l-1.2 1.2M8.8 11.4l-1.2 1.2a2.8 2.8 0 0 1-4-4l1.2-1.2" />
  </svg>
);

export const InfoIcon = () => (
  <svg {...base}>
    <circle cx="8" cy="8" r="6.2" />
    <path d="M8 7.2v4M8 4.8v.1" />
  </svg>
);

export const SearchIcon = () => (
  <svg {...base}>
    <circle cx="7" cy="7" r="4.4" />
    <path d="M10.2 10.2l3.6 3.6" />
  </svg>
);

export const PlusIcon = () => (
  <svg {...base}>
    <path d="M8 3.2v9.6M3.2 8h9.6" />
  </svg>
);

export const MoreIcon = () => (
  <svg {...base}>
    <circle cx="3.6" cy="8" r=".6" />
    <circle cx="8" cy="8" r=".6" />
    <circle cx="12.4" cy="8" r=".6" />
  </svg>
);

// Parity, Navigation: hide or show the meeting list
export const PanelIcon = () => (
  <svg {...base}>
    <rect x="1.8" y="2.6" width="12.4" height="10.8" rx="1.2" />
    <path d="M6 2.6v10.8M3.4 5.4h1M3.4 7.6h1" />
  </svg>
);
