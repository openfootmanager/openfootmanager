/**
 * Stands in for Tauri's `Channel` in tests that mock `@tauri-apps/api/core`: a test plays the
 * backend by calling `onmessage` on the channel the command was sent.
 */
export class FakeChannel<T = unknown> {
  onmessage: (message: T) => void;

  constructor(onmessage: (message: T) => void = () => {}) {
    this.onmessage = onmessage;
  }
}
