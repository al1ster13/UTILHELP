import { defineConfig } from 'vitest/config';

// Тесты приложения лежат только в src/; у admin/ свой package.json и свой vitest.
export default defineConfig({
  test: {
    include: ['src/**/*.test.ts'],
  },
});
