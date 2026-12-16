/**
 * @file extension/src/content/ui/theme.css.ts
 * @brief CSS theme (bảng màu teal của ứng dụng) và reset styles cô lập trong Shadow DOM.
 */

export const COMMON_SHADOW_RESET_CSS = `
  :host {
    all: initial;
    box-sizing: border-box;
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
    font-size: 13px;
    line-height: 1.5;
  }
  *, *::before, *::after {
    box-sizing: border-box;
  }
`;

export const COMMON_THEME_CSS = `
  @keyframes svmSlideIn {
    from {
      opacity: 0;
      transform: translateY(-16px) scale(0.96);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  @keyframes svmFadeIn {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }

  .svm-close-btn {
    background: transparent;
    border: none;
    color: #8593a1;
    cursor: pointer;
    font-size: 16px;
    line-height: 1;
    padding: 4px;
    border-radius: 4px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition: color 0.15s ease, background 0.15s ease;
  }
  .svm-close-btn:hover {
    color: #e4eaf0;
    background: #29333e;
  }

  .svm-status-badge {
    font-size: 10.5px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    letter-spacing: 0.2px;
  }
  .svm-badge-locked {
    background: rgba(255, 138, 143, 0.15);
    color: #ff8a8f;
    border: 1px solid rgba(255, 138, 143, 0.3);
  }
  .svm-badge-unlocked {
    background: rgba(111, 207, 142, 0.15);
    color: #6fcf8e;
    border: 1px solid rgba(111, 207, 142, 0.3);
  }

  .svm-input {
    width: 100%;
    box-sizing: border-box;
    background: #131a21;
    border: 1px solid #29333e;
    border-radius: 8px;
    padding: 8px 10px;
    color: #e4eaf0;
    font-size: 13px;
    outline: none;
    font-family: inherit;
    transition: border-color 0.15s ease, box-shadow 0.15s ease;
  }
  .svm-input:focus {
    border-color: #5ec4cc;
    box-shadow: 0 0 0 2px rgba(94, 196, 204, 0.2);
  }

  .svm-btn {
    padding: 7px 14px;
    border-radius: 6px;
    cursor: pointer;
    font-size: 12.5px;
    font-weight: 600;
    border: none;
    transition: background 0.15s ease, opacity 0.15s ease;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    white-space: nowrap;
    text-decoration: none;
  }
  .svm-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .svm-btn-primary {
    background: #5ec4cc;
    color: #06181a;
  }
  .svm-btn-primary:hover:not(:disabled) {
    background: #82d6dc;
  }
  .svm-btn-secondary {
    background: #29333e;
    color: #e4eaf0;
    border: 1px solid #374553;
  }
  .svm-btn-secondary:hover:not(:disabled) {
    background: #374553;
  }
  .svm-btn-bio {
    background: #6fcf8e;
    color: #06181a;
  }
  .svm-btn-bio:hover:not(:disabled) {
    background: #82d6dc;
  }

  @media (prefers-color-scheme: light) {
    .svm-close-btn {
      color: #7a8896;
    }
    .svm-close-btn:hover {
      color: #17212b;
      background: #eef1f4;
    }
    .svm-input {
      background: #f5f7f9;
      border-color: #c9d1d9;
      color: #17212b;
    }
    .svm-btn-primary {
      background: #0d7480;
      color: #ffffff;
    }
    .svm-btn-primary:hover:not(:disabled) {
      background: #0b646e;
    }
    .svm-btn-secondary {
      background: #eef1f4;
      color: #17212b;
      border-color: #c9d1d9;
    }
    .svm-btn-secondary:hover:not(:disabled) {
      background: #e1e6eb;
    }
  }
`;
