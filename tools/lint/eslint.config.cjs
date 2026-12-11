const parser = require('@typescript-eslint/parser');
const typescript = require('@typescript-eslint/eslint-plugin');

const correctness = {
  'no-duplicate-imports': ['error', { allowSeparateTypeImports: true }],
  'no-unreachable': 'error',
  'no-unsafe-finally': 'error',
  'no-sparse-arrays': 'error',
};

module.exports = [
  {
    files: ['**/*.ts', '**/*.tsx'],
    languageOptions: { parser },
    plugins: { '@typescript-eslint': typescript },
    rules: {
      ...correctness,
      '@typescript-eslint/no-unused-vars': ['error', { args: 'after-used' }],
    },
  },
  { files: ['**/*.cjs', '**/*.mjs'], rules: correctness },
];
