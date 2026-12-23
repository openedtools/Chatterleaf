import type { NextConfig } from 'next';

// A static export: Tauri serves these files, so there are no server routes, and ids travel as ?id=
const config: NextConfig = {
  output: 'export',
  trailingSlash: true,
  images: { unoptimized: true },
  devIndicators: false,
  reactStrictMode: true,
  // No generated AGENTS.md: the repository's own CLAUDE.md is the guide for agents here
  agentRules: false,
  experimental: { agentUpgrade: false },
};

export default config;
