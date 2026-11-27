export const providers = {
  chatgpt: { label: "ChatGPT", origin: "https://chatgpt.com", route: "c" },
  claude: { label: "Claude", origin: "https://claude.ai", route: "chat" },
  gemini: { label: "Gemini", origin: "https://gemini.google.com", route: "app" },
} as const;

export type Provider = keyof typeof providers;

export function hostPermission(provider: Provider): chrome.permissions.Permissions {
  return { origins: [`${providers[provider].origin}/*`] };
}
