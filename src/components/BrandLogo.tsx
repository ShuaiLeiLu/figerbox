import React from 'react';

/**
 * 智纹浏览器（FingerBox）原创科技蓝指纹盾牌 Logo
 */
export const BrandLogo: React.FC<{ className?: string }> = ({ className = 'w-7 h-7' }) => (
  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="none" className={className}>
    <defs>
      <linearGradient id="fb_shield_bg" x1="8" y1="4" x2="56" y2="60" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stopColor="#0EA5E9" />
        <stop offset="52%" stopColor="#2563EB" />
        <stop offset="100%" stopColor="#1E3A8A" />
      </linearGradient>
      <linearGradient id="fb_shield_rim" x1="12" y1="6" x2="52" y2="56" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stopColor="#BAE6FD" stopOpacity="0.9" />
        <stop offset="100%" stopColor="#60A5FA" stopOpacity="0.25" />
      </linearGradient>
    </defs>

    {/* Rounded Tech Shield */}
    <path
      d="M32 4.5L53.5 13.2C55.3 13.9 56.5 15.7 56.5 17.6V31.8C56.5 45.4 46.8 55.2 33.7 59.3C32.6 59.6 31.4 59.6 30.3 59.3C17.2 55.2 7.5 45.4 7.5 31.8V17.6C7.5 15.7 8.7 13.9 10.5 13.2L32 4.5Z"
      fill="url(#fb_shield_bg)"
      stroke="url(#fb_shield_rim)"
      strokeWidth="2"
    />

    {/* Subtle Top Gloss */}
    <path
      d="M32 7.5L51.8 15.5C52.8 15.9 53.5 16.9 53.5 18V23.5C44 26.8 20 26.8 10.5 23.5V18C10.5 16.9 11.2 15.9 12.2 15.5L32 7.5Z"
      fill="white"
      fillOpacity="0.11"
    />

    {/* Original Biometric Fingerprint Arcs */}
    <path
      d="M19.5 34.5C19.5 27.6 25.1 22 32 22C38.9 22 44.5 27.6 44.5 34.5C44.5 39.2 42.3 43.3 39 45.8"
      stroke="white"
      strokeWidth="2.8"
      strokeLinecap="round"
      strokeOpacity="0.92"
    />
    <path
      d="M24.2 39.8C23.7 38.2 23.5 36.4 23.5 34.5C23.5 29.8 27.3 26 32 26C36.7 26 40.5 29.8 40.5 34.5C40.5 37.8 39 40.8 36.6 42.6"
      stroke="#E0F2FE"
      strokeWidth="2.7"
      strokeLinecap="round"
    />
    <path
      d="M27.8 44.2C27.6 41.2 27.5 37.9 27.5 34.5C27.5 32 29.5 30 32 30C34.5 30 36.5 32 36.5 34.5C36.5 36.7 35.8 38.8 34.6 40.4"
      stroke="white"
      strokeWidth="2.6"
      strokeLinecap="round"
    />
    {/* Core Ridge + Tech Node */}
    <path
      d="M32 34.5V43.8"
      stroke="#7DD3FC"
      strokeWidth="2.8"
      strokeLinecap="round"
    />
    <circle cx="32" cy="16.5" r="2.1" fill="#7DD3FC" />
  </svg>
);
