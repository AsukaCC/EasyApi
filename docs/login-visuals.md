# 登录页流线背景

更新于 2026-12-26

[登录表单](../frontend/src/views/auth/LoginView.tsx)在桌面和移动端都保持居中。站点名称与 Logo 位于左上角，语言和主题切换位于右上角。输入、验证码和可选登录方式按原有条件显示。背景不占表单空间，长表单可随页面滚动。

## EasyApi 标志

![EasyApi 在浅色和深色背景上的效果](screenshots/easyapi-brand.png)

流线组成字母 E，右侧青色圆点呼应登录页上移动的光点。图标本身保持静止，背景透明。应用使用手绘的 [SVG 原稿](../frontend/public/logo.svg)，另有 [1024 × 1024 透明 PNG](brand/easyapi-logo.png) 可供下载。

[SiteLogo](../frontend/src/components/common/SiteLogo.tsx) 与[浏览器标签图标](../frontend/src/utils/branding.ts)共用地址校验和默认图标。设置自定义站点 Logo 后，页面保留原来的圆角。清空设置或地址无效时，恢复默认标志。站点名称通过[显示规则](../frontend/src/utils/siteName.ts)处理，无需修改已有数据库。

## 动效和无障碍

[LoginLayout](../frontend/src/components/auth/LoginLayout.tsx)用内联 SVG 绘制一束曲线，少量光点沿曲线移动。每条曲线的起伏时间略微错开，光点以不同速度前进。它们只起装饰作用，不读取真实流量或输入内容，也不接收点击和键盘焦点。

[登录页样式](../frontend/src/components/auth/LoginLayout.css)使用 CSS 动画。横屏流线从左右两侧经过，手机竖屏改为斜向并淡化两端。背景跟随深浅主题，无需加载独立的插画文件。系统开启“减少动态效果”后，仅保留静止曲线，光点隐藏，提交按钮箭头不再移动。

## 旧版插画

旧版[深色](screenshots/login-tech-dark.png)和[浅色](screenshots/login-tech-day.png)截图用于对照。原插画由内置 Imagegen 生成，现已从前端资源中移除。

<details>
<summary>旧版插画生成记录</summary>

### 深色版生成提示词

```text
Use case: stylized-concept
Asset type: finished high-end 3D illustration for the visual half of an AI API gateway sign-in page. Only the artwork.
Primary request: a floating transparent gateway processor made of three separated square plates of optical glass stacked vertically, crisp rounded chamfered corners, viewed obliquely from above in isometric projection, top faces read as diamonds. Light passes through the plates. An intense brilliant icy-cyan square of light at its inner core, miniature etched circuitry, fine reflections and caustics suspended in the dark sapphire glass. The top layer is transparent, no symbol. The bottom has a delicate halo on a deep midnight blue plane. Fine luminous bundles of hairline data traces emerge from the device and route in precise parallel angular paths to the far left and right edges, with a few tiny luminous cyan junctions and lots of negative space. A few barely perceptible coordinate grid marks, sparing pinpoint particles, extraordinary subtle microdetails.
Style: iconic, precise and bold premium look of a sophisticated 3D technology brand. Polished photorealistic raytraced materials, dark almost black navy (#040a17) studio backdrop, lapis blue to arctic teal and cool white spectral highlights, a slight indigo edge refraction. Restrained glow, exceptional clarity, high contrast. The lit edges should be razor sharp, hardware light and elegant.
Framing: square 1:1 illustration, main glass stack centered both axes occupying about 57 percent of the frame width. All four corners and entire top and bottom of the object clearly visible with air around it. Smooth fade to near black navy around the perimeter, mostly quiet top and bottom margins. Isolated single focal point. No text whatsoever, no lettering, no logos, no glyphs, no interface or forms, no caption, no watermark, no numbers, no human, no space scene, no purple fog.
```

### 浅色版生成提示词

```text
Use case: lighting-weather
Asset type: light-mode sister illustration for the same product sign-in page, square.
Primary request: Relight the reference render as a daytime cool silver-blue studio scene, retaining the exact original geometry and composition. Keep all three stacked diamond-shaped transparent optical glass plates, the corners, bright central square, size in frame and viewing angle at the exact same positions. Change the backdrop to a very pale cool blue-grey studio atmosphere (#e3edf8), nearly uniform and clean along all four outer edges. A bright diffused sapphire contact shadow beneath the stack. The stack becomes substantial vibrant blue-tinted optical glass with deep inky cobalt and rich azure edges and luminous near-white cyan core, subtle iridescent teal reflections, richly detailed internal micro-circuitry. Emphasize deep saturated navy-blue contrast and crystal-clear bevelled contours against the lighter background. Preserve the delicate data traces that continue horizontally to each edge, but render the lines a strong electric blue with tiny teal junctions. The overall result looks like an expensive professional 3D product image for an AI gateway. Avoid blown highlights or washed-out glass, retain extremely clear silhouette and brilliant dimensionality in each layer. No other objects or logos, no letters, words, numbers, icons, captions or watermark, no form or UI elements.
```

</details>
