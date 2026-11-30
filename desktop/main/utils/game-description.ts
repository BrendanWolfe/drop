import { micromark } from "micromark";

export function libraryDescription(game: {
  mDescription: string;
  mShortDescription: string;
}): string {
  const full = game.mDescription.trim();
  if (full && full !== "# Default description.") return full;
  const short = game.mShortDescription.trim();
  return short && short !== "Default description."
    ? short
    : "No description has been added.";
}

export function renderGameDescription(
  markdown: string,
  objectUrl: (id: string) => string,
): string {
  // Server-relative image URLs need the authenticated object protocol on desktop.
  return micromark(markdown).replace(
    /<img src="\/api\/v1\/object\/([^"/?#]+)"/g,
    (_match, id: string) => `<img src="${objectUrl(id)}"`,
  );
}
