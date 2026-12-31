import { theme } from 'antd'
import type { ThemeConfig } from 'antd'

/** Built-in default primary color (monochrome ink). Used when no custom theme is configured. */
export const DEFAULT_PRIMARY = '#1A1A1A'

/** Parse a #RGB or #RRGGBB hex string into RGB channels. */
export function hexToRgb(hex: string): { r: number; g: number; b: number } {
  let h = hex.replace('#', '')
  if (h.length === 3) h = h.split('').map(c => c + c).join('')
  const num = parseInt(h, 16)
  return { r: (num >> 16) & 255, g: (num >> 8) & 255, b: num & 255 }
}

/** Build an rgba() string from a hex color and an alpha value. */
export function withAlpha(hex: string, alpha: number): string {
  const { r, g, b } = hexToRgb(hex)
  return `rgba(${r}, ${g}, ${b}, ${alpha})`
}

export function buildAppTheme(primary: string): ThemeConfig {
  return {
    algorithm: theme.defaultAlgorithm,
    token: {
      colorPrimary: primary,
      colorBgContainer: '#ffffff',
      colorBgElevated: '#ffffff',
      colorBgLayout: '#F5F4F1',
      colorBorder: '#DAD7D0',
      colorBorderSecondary: '#E7E5E0',
      colorText: '#1A1A1A',
      colorTextSecondary: '#6F6C66',
      colorTextTertiary: '#9B978F',
      borderRadius: 8,
      colorLink: primary,
      fontFamily: "-apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, 'Helvetica Neue', Arial, sans-serif",
    },
    components: {
      Layout: {
        siderBg: '#FBFAF8',
        headerBg: '#FBFAF8',
        bodyBg: '#F5F4F1',
      },
      Menu: {
        itemBg: 'transparent',
        subMenuItemBg: 'transparent',
        itemSelectedBg: '#EDEBE6',
        itemColor: '#55524C',
        itemHoverBg: '#F1EFEA',
        itemHoverColor: '#1A1A1A',
        itemSelectedColor: '#1A1A1A',
        itemBorderRadius: 6,
        itemMarginInline: 8,
        itemHeight: 34,
        groupTitleColor: '#9B978F',
      },
      Card: {
        colorBgContainer: '#ffffff',
        colorBorderSecondary: '#E7E5E0',
        borderRadiusLG: 10,
        headerFontSize: 12,
      },
      Table: {
        colorBgContainer: '#ffffff',
        headerBg: '#FAFAF8',
        headerColor: '#8A8680',
        rowHoverBg: '#F7F6F3',
        headerSplitColor: 'transparent',
      },
      Modal: {
        contentBg: '#ffffff',
        headerBg: '#ffffff',
      },
      Input: {
        colorBgContainer: '#ffffff',
        colorBorder: '#DAD7D0',
      },
      Select: {
        colorBgContainer: '#ffffff',
      },
      DatePicker: {
        colorBgContainer: '#ffffff',
      },
      Button: {
        primaryShadow: 'none',
        defaultShadow: 'none',
        fontWeight: 500,
      },
      Tabs: {
        itemColor: '#6F6C66',
        itemHoverColor: '#1A1A1A',
        itemSelectedColor: '#1A1A1A',
        inkBarColor: primary,
        horizontalItemGutter: 28,
      },
      // Use neutral gray for selection and hover to preserve contrast with dark themes
      // and avoid distracting highlights with vivid primary colors.
      Tree: {
        nodeSelectedBg: '#EDEBE6',
        nodeHoverBg: '#F1EFEA',
      },
    },
  }
}

export const COLORS = {
  siderBg: '#FBFAF8',
  headerBg: '#FBFAF8',
  pageBg: '#F5F4F1',
  cardBg: '#ffffff',
  cardBorder: '#E7E5E0',
  textPrimary: '#1A1A1A',
  textSecondary: '#6F6C66',
  textTertiary: '#9B978F',
  primary: DEFAULT_PRIMARY,
  orange: DEFAULT_PRIMARY,
  success: '#1B7F4D',
  warning: '#B45309',
  danger: '#C2410C',
}

/** Monochrome ink ramp — dark to light, matches the single-hue dashboard style. */
export const CHART_COLORS = ['#1A1A1A', '#55524C', '#8A8680', '#B0ACA4', '#C9C6BF', '#DDDAD3', '#6F6C66', '#3B3934']
