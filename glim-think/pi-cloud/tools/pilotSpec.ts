export const pins = {
  kind: "pinned", activityId: "common-error-20261006", versions: [
    { id: "common-error-20261006-completed-v1", sha256: "213c8f1da5a965942d1c4c0374563409b16995a76a2fe5a4b15641121d13649f" },
    { id: "common-error-20261006-completed-v2", sha256: "4f285911691c6ad5f20d5deb485cb7f565b853010611fdfe1b235cd84b41a292" },
  ],
};

// The instance ID is the entire command. No dynamic text, query, work ID
// or caller identity may come from a Workflow payload.
export const phases = [
  ["scout", "panel-v1-handoff", 7],
  ["critic", "panel-v1-compare", 7],
  ["scout", "panel-v1-claim", 3],
  ["critic", "panel-v1-fence", 2],
  ["scout", "panel-v1-resume", 4],
  ["critic", "panel-v1-audit", 4],
  ["scout", "panel-v1-closed", 1],
  ["critic", "panel-v1-closed", 1],
] as const;
