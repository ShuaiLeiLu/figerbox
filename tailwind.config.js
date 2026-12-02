export default {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    extend: {
      colors: {
        bit: {
          blue: '#2468f2',
          blueHover: '#1d56d8',
          blueLight: '#e8f0ff',
          sidebar: '#edf3ff',
          border: '#e5ebf5',
          bg: '#f2f5fa',
          text: '#1f2937',
          muted: '#64748b',
        },
      },
      fontFamily: {
        sans: [
          'PingFangSC-Regular',
          'SourceHanSansCN',
          'Microsoft YaHei',
          '-apple-system',
          'BlinkMacSystemFont',
          'Segoe UI',
          'sans-serif',
        ],
      },
    },
  },
  plugins: [],
};
