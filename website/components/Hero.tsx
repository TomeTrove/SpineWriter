"use client";

import { useRef } from "react";
import { motion, useReducedMotion, useScroll, useTransform } from "motion/react";
import { SITE, SHOT_SIZE } from "@/site.config.ts";
import { asset } from "@/lib/paths.ts";
import { WindowFrame } from "./WindowFrame.tsx";

/**
 * The top of the home page: the name, the tagline and two buttons, with the Reader screenshot in a
 * window frame that starts tilted back and settles flat as the page scrolls down.
 */
export function Hero() {
  const reduce = useReducedMotion();
  const frame = useRef<HTMLDivElement>(null);
  const { scrollYProgress } = useScroll({ target: frame, offset: ["start end", "center center"] });
  const rotateX = useTransform(scrollYProgress, [0, 1], [22, 0]);
  const scale = useTransform(scrollYProgress, [0, 1], [0.86, 1]);

  return (
    <section className="relative overflow-hidden">
      {/* Soft glows behind the hero. They drift slowly unless motion is reduced. */}
      <div aria-hidden="true" className="pointer-events-none absolute inset-0 -z-10">
        <motion.div
          className="absolute left-[10%] top-[-10%] h-[28rem] w-[28rem] rounded-full blur-3xl"
          style={{ background: "var(--glow)" }}
          animate={reduce ? undefined : { x: [0, 40, 0], y: [0, 20, 0] }}
          transition={{ duration: 14, repeat: Infinity, ease: "easeInOut" }}
        />
        <motion.div
          className="absolute right-[5%] top-[10%] h-[22rem] w-[22rem] rounded-full blur-3xl"
          style={{ background: "rgba(78, 201, 176, 0.18)" }}
          animate={reduce ? undefined : { x: [0, -30, 0], y: [0, 30, 0] }}
          transition={{ duration: 18, repeat: Infinity, ease: "easeInOut" }}
        />
        <div
          className="absolute inset-0 opacity-[0.06]"
          style={{
            backgroundImage: "linear-gradient(var(--text) 1px, transparent 1px), linear-gradient(90deg, var(--text) 1px, transparent 1px)",
            backgroundSize: "44px 44px",
          }}
        />
      </div>

      <div className="mx-auto max-w-6xl px-5 pb-12 pt-12 text-center sm:pt-16 md:pb-16 md:pt-28">
        <motion.p
          initial={reduce ? false : { opacity: 0, y: 12 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.5 }}
          className="mb-4 text-sm font-semibold uppercase tracking-[0.2em]"
          style={{ color: "var(--teal)" }}
        >
          {SITE.tagline}
        </motion.p>
        <motion.h1
          initial={reduce ? false : { opacity: 0, y: 18 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.6, delay: 0.1 }}
          className="brand-gradient text-5xl font-bold tracking-tight sm:text-6xl md:text-8xl"
        >
          {SITE.name}
        </motion.h1>
        <motion.p
          initial={reduce ? false : { opacity: 0, y: 18 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.6, delay: 0.2 }}
          className="mx-auto mt-5 max-w-2xl text-lg md:text-xl"
          style={{ color: "var(--text-muted)" }}
        >
          {SITE.heroLine}
        </motion.p>
        <motion.div
          initial={reduce ? false : { opacity: 0, y: 18 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.6, delay: 0.3 }}
          className="mt-8 flex flex-wrap items-center justify-center gap-3"
        >
          <a className="button primary" href={asset("/download/")}>Download</a>
          <a className="button" href={asset("/docs/getting-started/")}>Read the docs</a>
        </motion.div>

        <motion.div
          ref={frame}
          style={reduce ? undefined : { rotateX, scale, transformPerspective: 1400 }}
          className="mx-auto mt-10 max-w-5xl md:mt-16"
        >
          <WindowFrame>
            <img
              src={asset("/screenshots/reader.png")}
              alt="The Reader with the reading order on the right"
              width={SHOT_SIZE.width}
              height={SHOT_SIZE.height}
              className="block h-auto w-full"
            />
          </WindowFrame>
        </motion.div>
      </div>
    </section>
  );
}
