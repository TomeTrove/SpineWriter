"use client";

import { motion, useReducedMotion } from "motion/react";
import { FEATURES } from "@/site.config.ts";

/** The six feature cards. They fade up one after another as they come into view. */
export function FeatureCards() {
  const reduce = useReducedMotion();
  return (
    <ul className="grid gap-5 sm:grid-cols-2 lg:grid-cols-3">
      {FEATURES.map((feature, i) => (
        <motion.li
          key={feature.title}
          initial={reduce ? false : { opacity: 0, y: 28 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={{ once: true, amount: 0.4 }}
          transition={{ duration: 0.5, delay: (i % 3) * 0.1 }}
          whileHover={reduce ? undefined : { y: -4 }}
          className="group rounded-xl border p-6 transition-shadow hover:shadow-xl"
          style={{ borderColor: "var(--border)", background: "var(--bg-card)" }}
        >
          <div
            className="mb-4 flex h-11 w-11 items-center justify-center rounded-lg text-lg font-semibold"
            style={{ background: "var(--glow)", color: "var(--accent-2)" }}
            aria-hidden="true"
          >
            {feature.icon}
          </div>
          <h3 className="mb-2 text-lg font-semibold">{feature.title}</h3>
          <p className="text-sm leading-relaxed" style={{ color: "var(--text-muted)" }}>
            {feature.details}
          </p>
        </motion.li>
      ))}
    </ul>
  );
}
