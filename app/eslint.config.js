// SPDX-License-Identifier: AGPL-3.0-or-later
// Strict lint: zero warnings (`eslint --max-warnings 0`). Never weaken these rules to make code pass.
import js from "@eslint/js";
import tseslint from "typescript-eslint";
import reactHooks from "eslint-plugin-react-hooks";
import formatjs from "eslint-plugin-formatjs";
import globals from "globals";

export default tseslint.config(
  { ignores: ["dist", "coverage", "src-tauri", "node_modules"] },
  {
    files: ["**/*.{ts,tsx}"],
    extends: [js.configs.recommended, ...tseslint.configs.strictTypeChecked, ...tseslint.configs.stylisticTypeChecked],
    languageOptions: {
      globals: globals.browser,
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    plugins: { "react-hooks": reactHooks, formatjs },
    rules: {
      ...reactHooks.configs.recommended.rules,
      // E8: every user-visible string comes from the message catalogues (src/i18n/locales).
      "formatjs/no-literal-string-in-jsx": [
        "error",
        { props: { include: [["*", "{aria-label,aria-description,title,placeholder,alt,label}"]] } },
      ],
      "@typescript-eslint/consistent-type-imports": "error",
      "@typescript-eslint/switch-exhaustiveness-check": "error",
      eqeqeq: "error",
      "no-console": "error",
    },
  },
  {
    // Tests may use literal strings (they type into inputs and match on catalogue text).
    files: ["src/**/*.test.{ts,tsx}", "src/test/**"],
    rules: { "formatjs/no-literal-string-in-jsx": "off" },
  },
  {
    files: ["*.config.{js,ts}"],
    languageOptions: { globals: globals.node },
  },
);
