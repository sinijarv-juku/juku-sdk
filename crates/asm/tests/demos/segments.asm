; Segments: a loader copied to 100h before it runs, and a driver moved to
; below the address at 6, which then leads to it.

        include 'rombios.inc' as rb

        org 0ca00h
boot:   lxi h, load(loader)     ; the loader's bytes, to where it runs
        lxi d, start(loader)
        lxi b, start(loader.bss) - start(loader)
        call copy
        jmp loader.run

; Copies BC bytes from HL to DE.
copy:   mov a, m
        stax d
        inx h
        inx d
        dcx b
        mov a, b
        ora c
        jnz copy
        ret

        segment loader, at 100h
.run:   lxi sp, 100h
        lhld 6                  ; the driver goes below the lowest module
        shld driver.next+1
        lxi d, -size(driver)
        dad d
        shld place
        xchg
        lxi h, start(driver)
        lxi b, start(driver.bss) - start(driver)
        call copy
        lhld place              ; moved: place - start(driver) added to
        lxi d, -start(driver)   ; each word that holds an address in it
        dad d
        xchg
        lxi h, moved
        mvi c, (moved_end - moved) / 2
.word:  push h                  ; DE: how far, HL: the next offset
        mov a, m
        inx h
        mov h, m
        mov l, a
        push d
        xchg
        lhld place
        dad d                   ; HL: the word's address where it now is
        pop d
        mov a, m
        add e
        mov m, a
        inx h
        mov a, m
        adc d
        mov m, a
        pop h
        inx h
        inx h
        dcr c
        jnz .word
        lhld place
        shld 6
        shld rb.userend
        jmp 0

        const
moved:  relocs driver           ; the words' offsets in it
moved_end:

        bss
place:  ds 2

        segment driver, reloc   ; moved by bytes when the program runs
        jmp answer
.next:  jmp 0                   ; set by the loader: an absolute address
answer: mov a, c
        cpi 12
        jnz driver.next         ; an address in it: in the table
        lxi h, count
        inr m
        lxi h, cstr('page')     ; in its own CONST, moved with it
        call rb.ttcon
        ret

        bss                     ; its own: moved with it
count:  ds 1
