// Shared by the private Worker and the read-only release verifier.
export const provider = "google-vertex";
export const model = "gemini-3.1-flash-lite";
export const agenda = "agenda:verification:ni:now";
export const permission = "aiplatform.endpoints.predict";
export const generationUrl = (project: string) => "https://aiplatform.googleapis.com/v1/projects/" +
  project + "/locations/global/publishers/google/models/" + model + ":generateContent";
export const packetAudience = (gateway: string, revision: number, packet: string, task: string, action: string) =>
  ["urn:rhizo:pi-google", gateway, revision, packet, task, action].join(":");
