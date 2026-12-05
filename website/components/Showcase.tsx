"use client";

import { motion, useReducedMotion } from "motion/react";
import { SHOWCASE, SHOT_SIZE } from "@/site.config.ts";
import { asset } from "@/lib/paths.ts";
import { WindowFrame } from "./WindowFrame.tsx";

/** The screenshots, one after another, alternating sides. Each links to the guide page it belongs to. */
export function Showcase() {
  const reduce = useReducedMotion();
  return (
    <div className="flex flex-col gap-14 md:gap-20">
      {SHOWCASE.map((shot, i) => (
        <motion.figure
          key={shot.image}
          initial={reduce ? false : { opacity: 0, y: 40 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={{ once: true, amount: 0.25 }}
          transition={{ duration: 0.7 }}
          className="grid items-center gap-8 md:grid-cols-5"
        >
          <div className={`md:col-span-3 ${i % 2 === 1 ? "md:order-2" : ""}`}>
            <WindowFrame>
              <img
                src={asset(`/screenshots/${shot.image}`)}
                alt={shot.alt}
                width={shot.size?.width ?? SHOT_SIZE.width}
                height={shot.size?.height ?? SHOT_SIZE.height}
                loading="lazy"
                className="block h-auto w-full"
              />
            </WindowFrame>
          </div>
          <figcaption className={`md:col-span-2 ${i % 2 === 1 ? "md:order-1" : ""}`}>
            <h3 className="text-2xl font-semibold">{shot.caption}</h3>
            <a className="mt-4 inline-block font-semibold" href={asset(`/docs/${shot.docs}/`)}>
              Read about this in the guide →
            </a>
          </figcaption>
        </motion.figure>
      ))}
    </div>
  );
}
