/** The longest first or last name a manager may have: `MANAGER_NAME_MAX_LENGTH` in Rust. */
export const MANAGER_NAME_MAX_LENGTH = 30;

/**
 * Whether Rust would refuse `name` for its length (`manager_identity`). It counts the characters of
 * the trimmed name, where `.length` and an input's `maxLength` count some letters twice.
 */
export function isManagerNameTooLong(name: string): boolean {
  return Array.from(name.trim()).length > MANAGER_NAME_MAX_LENGTH;
}
